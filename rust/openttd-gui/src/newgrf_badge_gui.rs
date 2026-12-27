/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI functions related to `NewGRF` badges (`newgrf_badge_gui.cpp`): their names and columns, the
//! badge items of drop-down lists, the configuration of the classes and the row of filters.
//!
//! What a window keeps of them, [`GUIBadgeClasses`] and [`BadgeFilters`], is in the core, since
//! C++ windows hold it too. For those the last part has an export for each function.

use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{
    Colours, FontSize, PaletteID, SpriteID, StringAlignment, TextColour,
};
use openttd_kernels::gui_api::{
    BadgeClassConfigItem, BadgeFilters, BadgeRef, BadgeSpan, CalendarDate, Dimension, DropDownList,
    DropDownListItem, DropDownListItemBase, DropDownListStringItem, DropDownOption,
    DropDownOptions, DropDownSpacer, DropDownString, DropDownToggle, DropDownUnselectable,
    GUIBadgeClasses, PAL_NONE, Point, Rect, TextStyle, UpDownButtons, WidgetID, WidgetType,
    WindowRecord, WindowRef, append_list_separator, append_string_in_place, at_right, badges,
    draw_sprite_ignore_padding, draw_string_multi_line, draw_up_down_buttons,
    get_badge_class_config_item, get_badge_maximal_dimension, get_badge_sprite, get_rail_type_info,
    get_road_type_info, get_string, make_drop_down_list_divider_item,
    make_drop_down_list_icon_item, make_drop_down_list_string_item, make_nwidgets, of_base,
    reset_badge_class_configuration, scale_gui_trad, setting_button_size, used_badge_classes,
    widget_dimensions, with_badge_class_configuration,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_badge_type::{BadgeClassID, BadgeFlag, BadgeID};
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::RoadType;
use openttd_kernels::services::ffi_slice;
use openttd_kernels::services_assert::shared;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_BADGE_CONFIG_FILTERS, STR_BADGE_CONFIG_ICONS, STR_BADGE_CONFIG_RESET,
    STR_BADGE_FILTER_ANY_LABEL, STR_BADGE_FILTER_IS_LABEL, STR_BADGE_NAME_LIST,
    STR_JUST_CURRENCY_SHORT, STR_JUST_STRING, STR_NULL,
};
use openttd_kernels::widget::part_functions::{nwidget_id, set_fill, set_resize, set_string_tip};
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::rc::Rc;

use crate::dropdown::{replace_drop_down_list, show_drop_down_list};

/// `DrawBadgeNameList`: draw names for a list of badge labels. Returns the vertical position after
/// drawing is complete.
#[must_use]
pub(crate) fn draw_badge_name_list(mut r: Rect, badges: BadgeSpan) -> i32 {
    let name_of = |badge: BadgeRef| Some(badge.name()).filter(|&name| name != STR_NULL);

    let listed = badges.iter().filter_map(BadgeRef::get);
    let class_indexes: BTreeSet<_> = listed.map(BadgeRef::class_index).collect();

    for class_index in class_indexes {
        let Some(class_name) = BadgeRef::get_class_badge(class_index).and_then(name_of) else {
            continue;
        };

        let mut s = Vec::new();
        for badge in badges.iter().filter_map(BadgeRef::get) {
            let Some(name) = name_of(badge) else {
                continue;
            };
            if badge.class_index() != class_index {
                continue;
            }
            let flags = badge.flags();
            if flags.test(BadgeFlag::NameListSkip) {
                continue;
            }

            if !s.is_empty() {
                if flags.test(BadgeFlag::NameListFirstOnly) {
                    continue;
                }
                append_list_separator(&mut s);
            }
            append_string_in_place(&mut s, name);
            if flags.test(BadgeFlag::NameListStop) {
                break;
            }
        }

        if s.is_empty() {
            continue;
        }

        let text = get_string(STR_BADGE_NAME_LIST, [string(class_name), String(&s)]);
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            ..TextStyle::DEFAULT
        };
        r.top = draw_string_multi_line(r, &text, style);
    }

    r.top
}

/// A string as a parameter of another.
fn string(id: StringID) -> openttd_kernels::strings_type::StringParameterData<'static> {
    Integer(id.base().into())
}

/// `DrawBadgeColumn`: draw a badge column group.
///
/// `r` is the rect to draw within, `column_group` the column to draw, `badges` the badges to draw,
/// `feature` the feature being used, `introduction_date` that of the item and `remap` the palette
/// remap to for company-coloured badges.
pub(crate) fn draw_badge_column(
    mut r: Rect,
    column_group: i32,
    gui_classes: &GUIBadgeClasses,
    badges: BadgeSpan,
    feature: GrfSpecFeature,
    introduction_date: Option<CalendarDate>,
    remap: PaletteID,
) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    for gc in &gui_classes.gui_classes {
        if i32::from(gc.column_group) != column_group {
            continue;
        }
        if !gc.visible {
            continue;
        }

        let width = scale_gui_trad(gc.size.width.cast_signed());
        for badge in badges.iter().filter_map(BadgeRef::get) {
            if badge.class_index() != gc.class_index {
                continue;
            }

            let ps = get_badge_sprite(shared(), badge, feature, introduction_date, remap);
            if ps.sprite == 0 {
                continue;
            }

            let place = r.with_width(width, rtl);
            draw_sprite_ignore_padding(ps.sprite, ps.pal, place, StringAlignment::SA_CENTER);
            break;
        }

        r = r.indent(width.wrapping_add(widget_dimensions().hsep_normal), rtl);
    }
}

/// What wears the badges of an item: a type, whose record lives for the process. The original's
/// item views the list of badges in that record.
#[derive(Clone, Copy, Debug)]
pub(crate) enum BadgedType {
    Rail(RailType),
    Road(RoadType),
}

impl BadgedType {
    fn badges(self) -> BadgeSpan {
        match self {
            Self::Rail(rt) => get_rail_type_info(rt).badges(),
            Self::Road(rt) => get_road_type_info(rt).badges(),
        }
    }

    fn introduction_date(self) -> CalendarDate {
        match self {
            Self::Rail(rt) => get_rail_type_info(rt).introduction_date(),
            Self::Road(rt) => get_road_type_info(rt).introduction_date(),
        }
    }

    /// `rt`, as the value of an item.
    fn value(self) -> i32 {
        match self {
            Self::Rail(rt) => rt.to_underlying().into(),
            Self::Road(rt) => rt.to_underlying().into(),
        }
    }

    /// The feature of the badges: that of road types for a tram type too.
    const fn feature(self) -> GrfSpecFeature {
        match self {
            Self::Rail(_) => GrfSpecFeature::GSF_RAILTYPES,
            Self::Road(_) => GrfSpecFeature::GSF_ROADTYPES,
        }
    }
}

/// `DropDownBadges`: drop down element that draws a list of badges, at the end of the row.
#[derive(Debug)]
struct DropDownBadges<B> {
    gui_classes: Rc<GUIBadgeClasses>,
    wearer: BadgedType,
    dim: Dimension,
    base: B,
}

impl<B> DropDownBadges<B> {
    fn new(gui_classes: &Rc<GUIBadgeClasses>, wearer: BadgedType, base: B) -> Self {
        let spacer = widget_dimensions().hsep_normal;
        let mut dim = Dimension::default();
        for gc in &gui_classes.gui_classes {
            if gc.column_group != 0 {
                continue;
            }
            let width = scale_gui_trad(gc.size.width.cast_signed()).wrapping_add(spacer);
            let height = scale_gui_trad(gc.size.height.cast_signed());
            dim.width = dim.width.wrapping_add_signed(width);
            dim.height = dim.height.max(height.cast_unsigned());
        }

        /* Remove trailing `hsep_normal` spacer. */
        if dim.width > 0 {
            dim.width = dim.width.wrapping_sub_signed(spacer);
        }

        Self {
            gui_classes: Rc::clone(gui_classes),
            wearer,
            dim,
            base,
        }
    }

    /// The width of the badges with the space beside them.
    fn indent(&self) -> i32 {
        let width = self.dim.width.cast_signed();
        width.wrapping_add(widget_dimensions().hsep_normal)
    }
}

impl<B: DropDownListItem> DropDownListItem for DropDownBadges<B> {
    of_base!(members, sort_string, selectable);

    fn height(&self) -> u32 {
        self.dim.height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        if self.dim.width == 0 {
            return self.base.width();
        }
        self.base.width().wrapping_add_signed(self.indent())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        if self.dim.width == 0 {
            self.base.on_click(r, pt)
        } else {
            self.base
                .on_click(r.indent(self.indent(), at_right(true)), pt)
        }
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        if self.dim.width == 0 {
            self.base.draw(full, r, sel, click_result, bg_colour);
        } else {
            let rtl = at_right(true);
            draw_badge_column(
                r.with_width(self.dim.width.cast_signed(), rtl),
                0,
                &self.gui_classes,
                self.wearer.badges(),
                self.wearer.feature(),
                Some(self.wearer.introduction_date()),
                PAL_NONE,
            );
            let r = r.indent(self.indent(), rtl);
            self.base.draw(full, r, sel, click_result, bg_colour);
        }
    }
}

/// The components of a badge item around its text and icon: the cost, in small letters, and the
/// badges behind it.
fn with_cost_and_badges(
    gui_classes: &Rc<GUIBadgeClasses>,
    wearer: BadgedType,
    cost: Vec<u8>,
    item: impl DropDownListItem + 'static,
) -> impl DropDownListItem + 'static {
    let item = DropDownSpacer::<_, true>::new(item);
    let item = DropDownString::<_, true>::with_font_size(FontSize::FS_SMALL, cost, item);
    DropDownBadges::new(gui_classes, wearer, item)
}

/// `MakeDropDownListBadgeItem` without a cost: a text with badges. The type is the value.
pub(crate) fn make_drop_down_list_badge_item(
    gui_classes: &Rc<GUIBadgeClasses>,
    wearer: BadgedType,
    str: Vec<u8>,
    masked: bool,
) -> impl DropDownListItem + 'static {
    let item = make_drop_down_list_string_item(str, wearer.value(), masked, false);
    with_cost_and_badges(gui_classes, wearer, Vec::new(), item)
}

/// `MakeDropDownListBadgeIconItem`: an icon and a text with a cost and badges. The type is the
/// value, and `dim` the place for the icon.
pub(crate) fn make_drop_down_list_badge_icon_item(
    gui_classes: &Rc<GUIBadgeClasses>,
    wearer: BadgedType,
    cost: i64,
    (dim, sprite): (Dimension, SpriteID),
    str: Vec<u8>,
    masked: bool,
) -> impl DropDownListItem + 'static {
    let icon = (sprite, PAL_NONE);
    let item = make_drop_down_list_icon_item(Some(dim), icon, str, wearer.value(), masked, false);
    let cost = get_string(STR_JUST_CURRENCY_SHORT, [Integer(cost.cast_unsigned())]);
    with_cost_and_badges(gui_classes, wearer, cost, item)
}

/// `DropDownMover`: drop down component that shows extra buttons, at the end of the row, to
/// indicate that the item can be moved up or down.
#[derive(Debug)]
struct DropDownMover<B> {
    /// Click result for up button. Button is inactive if 0.
    click_up: i32,
    /// Click result for down button. Button is inactive if 0.
    click_down: i32,
    /// Colour of buttons.
    button_colour: Colours,
    base: B,
}

impl<B> DropDownMover<B> {
    /// The place of the buttons in the rectangle of the item, and what is left for the base.
    fn split(r: Rect) -> (Rect, Rect) {
        let rtl = at_right(true);
        let size = setting_button_size();
        let w = size.width.cast_signed();
        let buttons = r.with_width(w, rtl);
        (
            buttons.centre_to_height(size.height.cast_signed()),
            r.indent(w.wrapping_add(widget_dimensions().hsep_wide), rtl),
        )
    }
}

impl<B: DropDownListItem> DropDownListItem for DropDownMover<B> {
    of_base!(members, sort_string, selectable);

    fn height(&self) -> u32 {
        setting_button_size().height.max(self.base.height())
    }

    fn width(&self) -> u32 {
        let buttons = setting_button_size().width;
        let width = buttons.wrapping_add_signed(widget_dimensions().hsep_wide);
        width.wrapping_add(self.base.width())
    }

    fn on_click(&self, r: Rect, pt: Point) -> i32 {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let w = setting_button_size().width.cast_signed();

        let (br, rest) = Self::split(r);
        if br.with_width(w / 2, rtl).contains(pt) {
            return self.click_up;
        }
        if br.with_width(w / 2, !rtl).contains(pt) {
            return self.click_down;
        }

        self.base.on_click(rest, pt)
    }

    fn draw(&self, full: Rect, r: Rect, sel: bool, click_result: i32, bg_colour: Colours) {
        let mut state = 0;
        if sel && click_result != 0 {
            if click_result == self.click_up {
                state = 1;
            }
            if click_result == self.click_down {
                state = 2;
            }
        }

        let (br, rest) = Self::split(r);
        draw_up_down_buttons(UpDownButtons {
            corner: Point {
                x: br.left,
                y: br.top,
            },
            button_colour: self.button_colour,
            state,
            clickable_up: self.click_up != 0,
            clickable_down: self.click_down != 0,
        });

        self.base.draw(full, rest, sel, click_result, bg_colour);
    }
}

/// `BADGE_CLICK_MOVE_UP`. No button gives 0, `BADGE_CLICK_NONE`.
const BADGE_CLICK_MOVE_UP: i32 = 1;
/// `BADGE_CLICK_MOVE_DOWN`.
const BADGE_CLICK_MOVE_DOWN: i32 = 2;
/// `BADGE_CLICK_TOGGLE_ICON`.
const BADGE_CLICK_TOGGLE_ICON: i32 = 3;
/// `BADGE_CLICK_TOGGLE_FILTER`.
const BADGE_CLICK_TOGGLE_FILTER: i32 = 4;

/// The result of an item for a class: `class_index.base()` as the `int` that a list holds.
const fn class_value(class_index: BadgeClassID) -> i32 {
    class_index.base().cast_signed()
}

/// A heading of the configuration.
fn make_heading(text: StringID) -> DropDownUnselectable<DropDownListStringItem> {
    DropDownUnselectable::new(make_drop_down_list_string_item(
        get_string(text, []),
        -1,
        false,
        false,
    ))
}

/// The item for a class with a toggle, which a click gives as `click`.
fn make_toggle_item(
    class_badge: BadgeRef,
    on: bool,
    click: i32,
    bg_colour: Colours,
) -> DropDownToggle<DropDownString<DropDownListItemBase>> {
    let value = class_value(class_badge.class_index());
    let name = get_string(class_badge.name(), []);
    let item = make_drop_down_list_string_item(name, value, false, false);
    DropDownToggle::new(on, click, Colours::COLOUR_YELLOW, bg_colour, item)
}

/// `BuildBadgeClassConfigurationList`. `columns` is the number of columns, and
/// `column_separators` has the text below each, or `STR_NULL` for a line.
fn build_badge_class_configuration_list(
    gui_classes: &GUIBadgeClasses,
    columns: u32,
    column_separators: &[StringID],
    bg_colour: Colours,
) -> DropDownList {
    let mut list = DropDownList::new();

    let reset = get_string(STR_BADGE_CONFIG_RESET, []);
    list.push(make_drop_down_list_string_item(
        reset,
        i32::MAX,
        false,
        false,
    ));
    let classes = gui_classes.gui_classes.as_slice();
    let ([front, ..], [.., back]) = (classes, classes) else {
        return list;
    };
    list.push(make_drop_down_list_divider_item());
    list.push(make_heading(STR_BADGE_CONFIG_ICONS));

    let mut separators = column_separators.iter();
    for i in 0..columns {
        for gc in classes {
            if u32::from(gc.column_group) != i {
                continue;
            }
            if gc.size.width == 0 {
                continue;
            }

            let at_start = i == 0 && gc.class_index == front.class_index;
            let at_end = i == columns - 1 && gc.class_index == back.class_index;
            let class_badge = BadgeRef::of_class(gc.class_index);
            list.push(DropDownMover {
                click_up: if at_start { 0 } else { BADGE_CLICK_MOVE_UP },
                click_down: if at_end { 0 } else { BADGE_CLICK_MOVE_DOWN },
                button_colour: Colours::COLOUR_YELLOW,
                base: make_toggle_item(class_badge, gc.visible, BADGE_CLICK_TOGGLE_ICON, bg_colour),
            });
        }

        match separators.next() {
            None => {}
            Some(&STR_NULL) => list.push(make_drop_down_list_divider_item()),
            Some(&separator) => {
                let text = get_string(separator, []);
                let value = i32::MIN.wrapping_add_unsigned(i);
                list.push(make_drop_down_list_string_item(text, value, false, true));
            }
        }
    }

    list.push(make_drop_down_list_divider_item());
    list.push(make_heading(STR_BADGE_CONFIG_FILTERS));

    for &badge_class_index in &gui_classes.classes {
        let badge = BadgeRef::of_class(badge_class_index);
        if !badge.flags().test(BadgeFlag::HasText) {
            continue;
        }

        let (config, _) = get_badge_class_config_item(gui_classes.feature, badge);
        list.push(make_toggle_item(
            badge,
            config.show_filter,
            BADGE_CLICK_TOGGLE_FILTER,
            bg_colour,
        ));
    }

    list
}

/// Show the configuration of the classes of a window below its widget `button`. The list stays open
/// after a choice, and the window replaces it.
pub(crate) fn show_badge_configuration_list(
    w: WindowRef,
    gui_classes: &GUIBadgeClasses,
    columns: u32,
    column_separators: &[StringID],
    bg_colour: Colours,
    button: WidgetID,
) {
    let list =
        build_badge_class_configuration_list(gui_classes, columns, column_separators, bg_colour);
    let options = DropDownOptions::from_element(DropDownOption::Persist);
    show_drop_down_list(w, list, -1, button, 0, options);
}

/// The place of a class in the configuration of a feature.
fn position_in(config: &[BadgeClassConfigItem], class_badge: BadgeRef) -> Option<usize> {
    config.iter().position(|item| item.is_of(class_badge))
}

/// `BadgeClassToggleVisibility`: toggle badge class visibility.
fn badge_class_toggle_visibility(
    feature: GrfSpecFeature,
    class_badge: BadgeRef,
    click_result: i32,
    choices: &mut BadgeFilters,
) {
    let hides_filter = with_badge_class_configuration(feature, |config| {
        let Some(it) = position_in(config, class_badge) else {
            return false;
        };
        let display = &mut config[it].display;

        if click_result == BADGE_CLICK_TOGGLE_ICON {
            display.show_icon = !display.show_icon;
        }
        if click_result == BADGE_CLICK_TOGGLE_FILTER {
            display.show_filter = !display.show_filter;
            return !display.show_filter;
        }
        false
    });
    if hides_filter {
        choices.reset_badge_filter(class_badge.class_index());
    }
}

/// The class that is shown before or after another, and whether there is any class to show.
struct Neighbour(Option<BadgeRef>);

impl Neighbour {
    /// The neighbour `step` places on, or none if no class is shown at all.
    fn find(feature: GrfSpecFeature, class_badge: BadgeRef, step: isize) -> Option<Self> {
        let gui_classes = GUIBadgeClasses::new(feature);
        let class_index = class_badge.class_index();
        let mut classes = gui_classes.gui_classes.iter();
        let pos_cur = classes.position(|gc| gc.class_index == class_index)?;
        let other = pos_cur.checked_add_signed(step);
        let other = other.and_then(|other| gui_classes.gui_classes.get(other));
        Some(Self(other.map(|gc| BadgeRef::of_class(gc.class_index))))
    }
}

/// `BadgeClassMovePrevious`: move the badge class to the previous position.
fn badge_class_move_previous(feature: GrfSpecFeature, class_badge: BadgeRef) {
    let Some(Neighbour(previous)) = Neighbour::find(feature, class_badge, -1) else {
        return;
    };

    with_badge_class_configuration(feature, |config| {
        let Some(it) = position_in(config, class_badge) else {
            return;
        };

        let Some(pos_prev) = previous.and_then(|previous| position_in(config, previous)) else {
            if config[it].display.column > 0 {
                config[it].display.column -= 1;
            }
            return;
        };

        if config[it].display.column > config[pos_prev].display.column {
            config[it].display.column -= 1;
        } else {
            /* Rotate elements right so that it is placed before pos_prev, maintaining order of non-visible elements. */
            config[pos_prev..=it].rotate_right(1);
        }
    });
}

/// `BadgeClassMoveNext`: move the badge class to the next position. `columns` is the maximum
/// column number permitted.
fn badge_class_move_next(feature: GrfSpecFeature, class_badge: BadgeRef, columns: u32) {
    let Some(Neighbour(next)) = Neighbour::find(feature, class_badge, 1) else {
        return;
    };

    with_badge_class_configuration(feature, |config| {
        let Some(it) = position_in(config, class_badge) else {
            return;
        };

        let Some(pos_next) = next.and_then(|next| position_in(config, next)) else {
            if config[it].display.column < columns.wrapping_sub(1) {
                config[it].display.column += 1;
            }
            return;
        };

        if config[it].display.column < config[pos_next].display.column {
            config[it].display.column += 1;
        } else {
            /* Rotate elements left so that it is placed after pos_next, maintaining order of non-visible elements. */
            config[it..=pos_next].rotate_left(1);
        }
    });
}

/// `HandleBadgeConfigurationDropDownClick`: handle the badge configuration drop down selection.
///
/// `columns` is the maximum column number permitted, `result` the selected dropdown item value and
/// `click_result` the dropdown click result. Returns true iff the caller should reinitialise their
/// widgets.
#[must_use]
pub(crate) fn handle_badge_configuration_drop_down_click(
    feature: GrfSpecFeature,
    columns: u32,
    result: i32,
    click_result: i32,
    choices: &mut BadgeFilters,
) -> bool {
    if result == i32::MAX {
        reset_badge_class_configuration(feature);
        return true;
    }

    let class_index = BadgeClassID::from_base(result.cast_unsigned());
    let Some(class_badge) = BadgeRef::get_class_badge(class_index) else {
        return false;
    };

    match click_result {
        // Move down button.
        BADGE_CLICK_MOVE_DOWN => badge_class_move_next(feature, class_badge, columns),
        // Move up button.
        BADGE_CLICK_MOVE_UP => badge_class_move_previous(feature, class_badge),
        BADGE_CLICK_TOGGLE_ICON | BADGE_CLICK_TOGGLE_FILTER => {
            badge_class_toggle_visibility(feature, class_badge, click_result, choices);
        }
        _ => {}
    }

    true
}

/// `NWidgetBadgeFilter::GetStringParameter`: the text of the filter with the ID `widget`.
///
/// # Panics
/// The row has no such filter.
#[must_use]
pub(crate) fn get_badge_filter_string(filters: &BadgeFilters, widget: WidgetID) -> Vec<u8> {
    let badge_class = filters.class_of(widget).expect("a filter of the row");
    let class_name = string(BadgeRef::of_class(badge_class).name());
    let Some(badge) = filters.choice(badge_class).and_then(BadgeRef::get) else {
        return get_string(STR_BADGE_FILTER_ANY_LABEL, [class_name]);
    };

    get_string(
        STR_BADGE_FILTER_IS_LABEL,
        [class_name, string(badge.name())],
    )
}

/// `NWidgetBadgeFilter::GetDropDownList`: get the drop down list of badges for the filter with the
/// ID `widget`. `palette` is used to remap badge sprites.
///
/// # Panics
/// The row has no such filter.
#[must_use]
fn get_badge_filter_drop_down_list(
    filters: &BadgeFilters,
    widget: WidgetID,
    palette: PaletteID,
) -> DropDownList {
    let badge_class = filters.class_of(widget).expect("a filter of the row");
    let feature = filters.feature;
    let bc = BadgeRef::of_class(badge_class);
    let mut list = DropDownList::new();

    /* Add item for disabling filtering. */
    let any = get_string(STR_BADGE_FILTER_ANY_LABEL, [string(bc.name())]);
    list.push(make_drop_down_list_string_item(any, -1, false, false));
    list.push(make_drop_down_list_divider_item());

    /* Add badges */
    let d = get_badge_maximal_dimension(badge_class, feature);
    let scale = |size: u32| scale_gui_trad(size.cast_signed()).cast_unsigned();
    let d = Dimension {
        width: scale(d.width),
        height: scale(d.height),
    };

    let start = list.len();

    for badge in badges() {
        if badge.class_index() != badge_class {
            continue;
        }
        if badge.index() == bc.index() {
            continue;
        }
        if badge.name() == STR_NULL {
            continue;
        }
        if !badge.features().test(feature) {
            continue;
        }

        let name = get_string(badge.name(), []);
        let value = badge.index().base().cast_signed();
        let ps = get_badge_sprite(shared(), badge, feature, None, palette);
        if ps.sprite == 0 {
            list.push(make_drop_down_list_string_item(name, value, false, false));
        } else {
            let icon = (ps.sprite, ps.pal);
            list.push(make_drop_down_list_icon_item(
                Some(d),
                icon,
                name,
                value,
                false,
                false,
            ));
        }
    }

    list.sort_naturally(start);

    list
}

/// `AddBadgeDropdownFilters`: add badge drop down filter widgets to the container
/// `container_id` of the window `w`, whose first gets the ID after `widget`.
///
/// Returns the row without choices, for [`BadgeFilters::set_row`]. No borrow of the window's
/// filters may last over this call, which takes the focus away from an old filter.
///
/// # Panics
/// The window has no such container.
#[must_use]
pub(crate) fn add_badge_dropdown_filters(
    w: WindowRef,
    container_id: WidgetID,
    widget: WidgetID,
    colour: Colours,
    feature: GrfSpecFeature,
) -> BadgeFilters {
    let container = w.widget(container_id);
    let container = container.expect("the window has the container");
    container.clear(w);

    /* Get list of classes used by feature. */
    let mut classes = used_badge_classes(feature);
    classes.retain(|&class_index| {
        let class_badge = BadgeRef::of_class(class_index);
        let (config, _) = get_badge_class_config_item(feature, class_badge);
        config.show_filter
    });

    let row = BadgeFilters::row(widget + 1, feature, classes);
    for widget in row.first..row.last {
        // `NWidgetBadgeFilter`: the row has its feature and class.
        let parts = [
            nwidget_id(WidgetType::WWT_DROPDOWN, colour, widget),
            set_string_tip(STR_JUST_STRING, STR_NULL),
            set_fill(1, 0),
            set_resize(1, 0),
        ];
        let _ = make_nwidgets(&parts, Some(container));
    }
    row
}

/// Show the list of the filter `widget` of the window `w` below it.
pub(crate) fn show_badge_filter_list(
    w: WindowRef,
    filters: &BadgeFilters,
    widget: WidgetID,
    palette: PaletteID,
) {
    let list = get_badge_filter_drop_down_list(filters, widget, palette);
    show_drop_down_list(w, list, -1, widget, 0, DropDownOptions::EMPTY);
}

/// Take the choice `index` of the list of the filter `widget`: a badge, or any if it is negative.
///
/// # Panics
/// The row has no such filter.
pub(crate) fn select_badge_filter(filters: &mut BadgeFilters, widget: WidgetID, index: i32) {
    if index < 0 {
        let badge_class = filters.class_of(widget).expect("a filter of the row");
        filters.reset_badge_filter(badge_class);
    } else {
        filters.set_badge_filter(BadgeID::from_base(index.cast_unsigned()));
    }
}

/* Exports for the C++ windows (newgrf_badge_gui.h). */

/// `DrawBadgeNameList`.
///
/// # Safety
/// `r` is readable.
#[expect(unsafe_code, reason = "a C ABI export that reads its rect")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_badge_name_list(
    r: *const Rect,
    badges: BadgeSpan,
) -> i32 {
    // SAFETY: This function's contract.
    draw_badge_name_list(unsafe { r.read() }, badges)
}

/// `DrawBadgeColumn`. `introduction_date` is null for none.
///
/// # Safety
/// `r` is readable, and `introduction_date` null or readable.
#[expect(unsafe_code, reason = "a C ABI export that reads its arguments")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_badge_column(
    r: *const Rect,
    column_group: i32,
    gui_classes: &GUIBadgeClasses,
    badges: BadgeSpan,
    feature: GrfSpecFeature,
    introduction_date: *const CalendarDate,
    remap: PaletteID,
) {
    // SAFETY: This function's contract.
    let (r, date) = unsafe { (r.read(), introduction_date.as_ref().copied()) };
    draw_badge_column(r, column_group, gui_classes, badges, feature, date, remap);
}

/// `ShowDropDownList(w, BuildBadgeClassConfigurationList(...), -1, button, 0, Persist)`.
///
/// # Safety
/// `w` is a live window, and `column_separators` has `separator_count` strings.
#[expect(unsafe_code, reason = "a C ABI export that borrows its arguments")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_badge_configuration_list(
    w: *mut WindowRecord,
    gui_classes: &GUIBadgeClasses,
    columns: u32,
    column_separators: *const StringID,
    separator_count: usize,
    bg_colour: Colours,
    button: WidgetID,
) {
    // SAFETY: This function's contract.
    let separators = unsafe { ffi_slice(column_separators, separator_count) };
    show_badge_configuration_list(
        WindowRef::new(w),
        gui_classes,
        columns,
        separators,
        bg_colour,
        button,
    );
}

/// `ReplaceDropDownList(w, BuildBadgeClassConfigurationList(...), -1)`.
///
/// # Safety
/// `w` is a live window, and `column_separators` has `separator_count` strings.
#[expect(unsafe_code, reason = "a C ABI export that borrows its arguments")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_replace_badge_configuration_list(
    w: *mut WindowRecord,
    gui_classes: &GUIBadgeClasses,
    columns: u32,
    column_separators: *const StringID,
    separator_count: usize,
    bg_colour: Colours,
) {
    // SAFETY: This function's contract.
    let separators = unsafe { ffi_slice(column_separators, separator_count) };
    let list = build_badge_class_configuration_list(gui_classes, columns, separators, bg_colour);
    replace_drop_down_list(WindowRef::new(w), list, Some(-1));
}

/// `HandleBadgeConfigurationDropDownClick`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_handle_badge_configuration_drop_down_click(
    feature: GrfSpecFeature,
    columns: u32,
    result: i32,
    click_result: i32,
    choices: &mut BadgeFilters,
) -> u8 {
    handle_badge_configuration_drop_down_click(feature, columns, result, click_result, choices)
        .into()
}

/// `AddBadgeDropdownFilters`, whose row goes to `filters`, which keep their choices.
///
/// # Safety
/// `w` is a live window, and `filters` live.
#[expect(unsafe_code, reason = "a C ABI export that stores the row")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_add_badge_dropdown_filters(
    w: *mut WindowRecord,
    container_id: WidgetID,
    widget: WidgetID,
    colour: Colours,
    feature: GrfSpecFeature,
    filters: *mut BadgeFilters,
) {
    let w = WindowRef::new(w);
    let row = add_badge_dropdown_filters(w, container_id, widget, colour, feature);
    // SAFETY: This function's contract; the borrow begins after the last call to the window.
    unsafe { &mut *filters }.set_row(row);
}

/// `NWidgetBadgeFilter::GetStringParameter`, whose bytes go to the sink.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_badge_filter_string(
    filters: &BadgeFilters,
    widget: WidgetID,
    append: extern "C" fn(*mut c_void, *const u8, usize),
    result: *mut c_void,
) {
    let text = get_badge_filter_string(filters, widget);
    append(result, text.as_ptr(), text.len());
}

/// `ShowDropDownList(w, GetDropDownList(palette), -1, widget, 0)` of the filter `widget`.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_badge_filter_list(
    w: *mut WindowRecord,
    filters: &BadgeFilters,
    widget: WidgetID,
    palette: PaletteID,
) {
    show_badge_filter_list(WindowRef::new(w), filters, widget, palette);
}

/// [`select_badge_filter`].
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_select_badge_filter(
    filters: &mut BadgeFilters,
    widget: WidgetID,
    index: i32,
) {
    select_badge_filter(filters, widget, index);
}
