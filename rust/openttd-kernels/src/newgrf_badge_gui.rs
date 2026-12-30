/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI functions related to `NewGRF` badges (`newgrf_badge_gui.h`): what windows of both languages
//! hold of them. `openttd-gui/src/newgrf_badge_gui.rs` has what draws, lists and filters.
//!
//! A C++ window holds [`GUIBadgeClasses`] and [`BadgeFilters`] in place, reads them without a call
//! and frees them by the exports below. An export that fills one makes everything first and stores
//! it last, so that no borrow of the record lasts over a call.

use crate::geometry_type::Dimension;
use crate::gfx_func::sprites::get_sprite_size;
use crate::industrytype::NativeVec;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_badge::{BadgeRef, badges, get_badge_sprite, used_badge_classes};
use crate::newgrf_badge_config::get_badge_class_config_item;
use crate::newgrf_badge_type::{BadgeClassID, BadgeID};
use crate::newgrf_specs::BadgeSpan;
use crate::services_assert::{native_assert, shared};
use crate::sprites::PAL_NONE;
use crate::table::strings::STR_NULL;
use crate::window_gui::widget_dimensions;
use crate::window_type::WidgetID;
use crate::zoom_func::scale_gui_trad;
use crate::zoom_type::ZoomLevel;

/// Maximal height of a badge sprite.
const MAX_BADGE_HEIGHT: u32 = 12;
/// Maximal width.
const MAX_BADGE_WIDTH: u32 = MAX_BADGE_HEIGHT * 2;

crate::abi::shared_records! {
    fn abi_record;
    /// `GUIBadgeClasses::Element`. The original's also views the label, which the class badge owns.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDGUIBadgeClass" ["newgrf_badge_gui"] => pub struct GUIBadgeClass {
        /// Badge class index.
        pub class_index: BadgeClassID => "BadgeClassID",
        /// Column group in UI. 0 = left, 1 = centre, 2 = right.
        pub column_group: u8,
        /// Whether the icon is visible.
        pub visible: bool,
        /// Order of element.
        pub sort_order: u32,
        /// Maximal size of this element.
        pub size: Dimension => "Dimension",
    }
    /// `GUIBadgeClasses`: the classes of badges that a feature uses, and their columns.
    #[derive(Debug)]
    "OpenTTDGUIBadgeClasses" ["newgrf_badge_gui"] => pub struct GUIBadgeClasses {
        /// The feature.
        pub feature: GrfSpecFeature => "GrfSpecFeature",
        /// List of badge classes.
        pub classes: NativeVec<BadgeClassID> => "RustVector<BadgeClassID>",
        /// The classes that have a sprite, in the order of display.
        pub gui_classes: NativeVec<GUIBadgeClass> => "RustVector<OpenTTDGUIBadgeClass>",
        /// The width of each column.
        pub column_widths: NativeVec<u32> => "RustVector<uint32_t>",
    }
    /// An entry of `BadgeFilterChoices`: the badge that a filter asks for.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDBadgeFilterChoice" ["newgrf_badge_gui"] => pub struct BadgeFilterChoice {
        /// The class of the filter.
        pub class_index: BadgeClassID => "BadgeClassID",
        /// The chosen badge.
        pub badge: BadgeID => "BadgeID",
    }
    /// The row of drop down filters of a window: the members of its `NWidgetBadgeFilter` widgets,
    /// and its `BadgeFilterChoices`.
    ///
    /// A widget keeps the class it was made for: another window can
    /// change the configuration, but not this row.
    #[derive(Debug)]
    "OpenTTDBadgeFilters" ["newgrf_badge_gui"] => pub struct BadgeFilters {
        /// The first filter widget.
        pub first: WidgetID,
        /// The widget ID after the last filter's.
        pub last: WidgetID,
        /// Feature of the filters.
        pub feature: GrfSpecFeature => "GrfSpecFeature",
        /// Badge class of each filter.
        pub classes: NativeVec<BadgeClassID> => "RustVector<BadgeClassID>",
        /// Badge filter choices, at most one for each class.
        pub choices: NativeVec<BadgeFilterChoice> => "RustVector<OpenTTDBadgeFilterChoice>",
    }
}

/// `GetBadgeMaximalDimension`: get the largest badge size (within limits) for a badge class.
#[must_use]
pub fn get_badge_maximal_dimension(
    class_index: BadgeClassID,
    feature: GrfSpecFeature,
) -> Dimension {
    let mut width = 0;

    for badge in badges() {
        if badge.class_index() != class_index {
            continue;
        }

        let ps = get_badge_sprite(shared(), badge, feature, None, PAL_NONE);
        if ps.sprite == 0 {
            continue;
        }

        width = width.max(get_sprite_size(ps.sprite, ZoomLevel::Normal).0.width);
        if width > MAX_BADGE_WIDTH {
            break;
        }
    }

    Dimension {
        width: width.min(MAX_BADGE_WIDTH),
        height: MAX_BADGE_HEIGHT,
    }
}

impl GUIBadgeClasses {
    /// `GUIBadgeClasses()`: no classes.
    pub const EMPTY: Self = Self {
        feature: GrfSpecFeature::from_underlying(0),
        classes: NativeVec::new(),
        gui_classes: NativeVec::new(),
        column_widths: NativeVec::new(),
    };

    /// Construct of list of badge classes and column groups to display.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Element::column_group is a uint8_t and sort_order a uint (newgrf_badge_gui.h)"
    )]
    #[must_use]
    pub fn new(feature: GrfSpecFeature) -> Self {
        /* Get list of classes used by feature. */
        let classes = used_badge_classes(feature);
        let mut gui_classes = Vec::new();
        let mut max_column = 0;
        for &class_index in &classes {
            let class_badge = BadgeRef::of_class(class_index);
            if class_badge.name() == STR_NULL {
                continue;
            }

            let size = get_badge_maximal_dimension(class_index, feature);
            if size.width == 0 {
                continue;
            }

            let (config, sort_order) = get_badge_class_config_item(feature, class_badge);

            gui_classes.push(GUIBadgeClass {
                class_index,
                column_group: config.column as u8,
                visible: config.show_icon,
                sort_order: sort_order as u32,
                size,
            });
            if config.show_icon {
                max_column = max_column.max(config.column);
            }
        }

        gui_classes.sort_by(|a, b| {
            (a.column_group, a.sort_order)
                .cmp(&(b.column_group, b.sort_order))
                .then_with(|| {
                    let (a, b) = (a.class_index, b.class_index);
                    BadgeRef::of_class(a).cmp_label(BadgeRef::of_class(b))
                })
        });

        /* Determine total width of visible badge columns. */
        let dimensions = widget_dimensions();
        let mut column_widths = vec![0_u32; max_column.wrapping_add(1) as usize];
        for el in &gui_classes {
            if !el.visible {
                continue;
            }
            // The group is the column's low byte. The original writes past the end if that is no
            // column, which takes a configuration written by hand.
            if let Some(width) = column_widths.get_mut(usize::from(el.column_group)) {
                let icon = scale_gui_trad(el.size.width.cast_signed());
                *width = width
                    .wrapping_add_signed(icon)
                    .wrapping_add_signed(dimensions.hsep_normal);
            }
        }

        /* Replace trailing `hsep_normal` spacer with wider `hsep_wide` spacer. */
        for badge_width in &mut column_widths {
            if *badge_width == 0 {
                continue;
            }
            *badge_width = badge_width
                .wrapping_sub_signed(dimensions.hsep_normal)
                .wrapping_add_signed(dimensions.hsep_wide);
        }

        Self {
            feature,
            classes: NativeVec::from_vec(classes),
            gui_classes: NativeVec::from_vec(gui_classes),
            column_widths: NativeVec::from_vec(column_widths),
        }
    }
}

impl BadgeFilters {
    /// `BadgeFilters()`: no row, and no choice.
    pub const EMPTY: Self = Self {
        first: 0,
        last: 0,
        feature: GrfSpecFeature::from_underlying(0),
        classes: NativeVec::new(),
        choices: NativeVec::new(),
    };

    /// A row of filters for these classes, whose first widget is `first`, without a choice.
    ///
    /// # Panics
    /// There are more classes than widget IDs.
    #[must_use]
    pub fn row(first: WidgetID, feature: GrfSpecFeature, classes: Vec<BadgeClassID>) -> Self {
        let last = (first..).nth(classes.len());
        Self {
            first,
            last: last.expect("a window has few filters"),
            feature,
            classes: NativeVec::from_vec(classes),
            choices: NativeVec::new(),
        }
    }

    /// Take over the widgets of another row and keep the choices.
    pub fn set_row(&mut self, row: Self) {
        let choices = std::mem::take(&mut self.choices);
        *self = Self { choices, ..row };
    }

    /// The badge class of the filter with the ID `widget`, or none for any other widget.
    #[must_use]
    pub fn class_of(&self, widget: WidgetID) -> Option<BadgeClassID> {
        if widget >= self.last {
            return None;
        }
        let place = usize::try_from(widget.checked_sub(self.first)?).ok()?;
        self.classes.get(place).copied()
    }

    /// The badge chosen for a class.
    #[must_use]
    pub fn choice(&self, badge_class_index: BadgeClassID) -> Option<BadgeID> {
        let mut choices = self.choices.iter();
        let found = choices.find(|choice| choice.class_index == badge_class_index);
        found.map(|choice| choice.badge)
    }

    /// `ResetBadgeFilter`: reset badge filter choice for a class.
    pub fn reset_badge_filter(&mut self, badge_class_index: BadgeClassID) {
        self.choices
            .edit(|choices| choices.retain(|choice| choice.class_index != badge_class_index));
    }

    /// `SetBadgeFilter`: set badge filter choice for a class. The badge class is inferred from the
    /// badge.
    ///
    /// # Panics
    /// There is no such badge.
    pub fn set_badge_filter(&mut self, badge_index: BadgeID) {
        let badge = BadgeRef::get(badge_index);
        native_assert!(badge.is_some());
        let badge = badge.expect("a list names badges that exist");
        let class_index = badge.class_index();
        self.reset_badge_filter(class_index);
        self.choices.push(BadgeFilterChoice {
            class_index,
            badge: badge_index,
        });
    }

    /// `BadgeDropdownFilter::Filter`: test if the given badges matches the filtered badge list.
    /// Returns true iff all required badges are present in the provided list.
    #[must_use]
    pub fn filter(&self, badges: BadgeSpan) -> bool {
        /* We want all filtered badges to match. */
        let mut choices = self.choices.iter();
        choices.all(|choice| badges.contains(choice.badge))
    }
}

/// `GUIBadgeClasses::GUIBadgeClasses(feature)`, of a record that holds nothing.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gui_badge_classes_make(
    gui_classes: &mut GUIBadgeClasses,
    feature: GrfSpecFeature,
) {
    *gui_classes = GUIBadgeClasses::new(feature);
}

/// `~GUIBadgeClasses`: free the lists.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gui_badge_classes_destroy(gui_classes: &mut GUIBadgeClasses) {
    gui_classes.classes = NativeVec::new();
    gui_classes.gui_classes = NativeVec::new();
    gui_classes.column_widths = NativeVec::new();
}

/// `~BadgeFilters`: free the lists.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_filters_destroy(filters: &mut BadgeFilters) {
    filters.classes = NativeVec::new();
    filters.choices = NativeVec::new();
}

/// `BadgeDropdownFilter::Filter`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_filters_filter(
    filters: &BadgeFilters,
    badges: BadgeSpan,
) -> u8 {
    filters.filter(badges).into()
}
