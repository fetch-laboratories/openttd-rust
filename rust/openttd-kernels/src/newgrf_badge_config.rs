/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functionality for `NewGRF` badge configuration (`newgrf_badge_config.cpp`): which classes of
//! badges a player shows for a feature, where, and with which filters.
//!
//! The windows of badges read and change it, the loader adds the classes of its files, and
//! `favs.cfg` keeps it. A borrow of the configuration lasts for one closure, which neither draws,
//! nor measures, nor resolves a sprite.

use crate::debug::format;
use crate::game_state::GameState;
use crate::ini_type::IniLoadFile;
use crate::newgrf::{GrfSpecFeature, GrfSpecFeatures};
use crate::newgrf_badge::{BadgeRef, class_badges};
use crate::services_assert::native_assert;
use crate::table::strings::STR_NULL;
use openttd_core::string_consumer::StringConsumer;

/// How a class of badges is shown for a feature: the members of `BadgeClassConfigItem` without its
/// label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadgeClassDisplay {
    /// UI column, feature-dependent.
    pub column: u32,
    /// Set if the badge icons should be displayed for this class.
    pub show_icon: bool,
    /// Set if a drop down filter should be added for this class.
    pub show_filter: bool,
}

impl BadgeClassDisplay {
    /// `EMPTY_CONFIG_ITEM`, and what a new class starts with.
    const DEFAULT: Self = Self {
        column: 0,
        show_icon: true,
        show_filter: false,
    };
}

/// `BadgeClassConfigItem`.
#[derive(Clone, Debug)]
pub struct BadgeClassConfigItem {
    /// Class label.
    label: Vec<u8>,
    /// How the class is shown.
    pub display: BadgeClassDisplay,
}

impl BadgeClassConfigItem {
    /// The item of a class that no player has arranged yet.
    fn of(class_badge: BadgeRef) -> Self {
        Self {
            label: class_badge.with_label(<[u8]>::to_vec),
            display: BadgeClassDisplay::DEFAULT,
        }
    }

    /// Whether this is the item of a class.
    #[must_use]
    pub fn is_of(&self, class_badge: BadgeRef) -> bool {
        class_badge.with_label(|label| self.label == label)
    }
}

/// `BadgeClassConfig::sections`: the configurable features, in the order of their numbers, and the
/// group of `favs.cfg` that keeps each.
const SECTIONS: [(GrfSpecFeature, &[u8]); 8] = [
    (GrfSpecFeature::GSF_TRAINS, b"badges_trains"),
    (GrfSpecFeature::GSF_ROADVEHICLES, b"badges_roadvehicles"),
    (GrfSpecFeature::GSF_SHIPS, b"badges_ships"),
    (GrfSpecFeature::GSF_AIRCRAFT, b"badges_aircraft"),
    (GrfSpecFeature::GSF_STATIONS, b"badges_stations"),
    (GrfSpecFeature::GSF_HOUSES, b"badges_houses"),
    (GrfSpecFeature::GSF_OBJECTS, b"badges_objects"),
    (GrfSpecFeature::GSF_ROADSTOPS, b"badges_roadstops"),
];

/// `BadgeClassConfig::CONFIGURABLE_FEATURES`.
const CONFIGURABLE_FEATURES: GrfSpecFeatures = GrfSpecFeatures::from_elements(&[
    GrfSpecFeature::GSF_TRAINS,
    GrfSpecFeature::GSF_ROADVEHICLES,
    GrfSpecFeature::GSF_SHIPS,
    GrfSpecFeature::GSF_AIRCRAFT,
    GrfSpecFeature::GSF_STATIONS,
    GrfSpecFeature::GSF_HOUSES,
    GrfSpecFeature::GSF_OBJECTS,
    GrfSpecFeature::GSF_ROADSTOPS,
]);

const GSF_END: usize = GrfSpecFeature::GSF_END.to_underlying() as usize;

/// `_badge_config`: the state of the badge class configuration, by feature.
static BADGE_CONFIG: GameState<[Vec<BadgeClassConfigItem>; GSF_END]> =
    GameState::new([const { Vec::new() }; GSF_END]);

/// Run `f` on the items of a feature.
#[expect(
    unsafe_code,
    reason = "a process-wide list, borrowed for one closure under the module's contract"
)]
fn with_items<R>(
    feature: GrfSpecFeature,
    f: impl FnOnce(&mut Vec<BadgeClassConfigItem>) -> R,
) -> R {
    // SAFETY: The module's contract: `f` calls nothing that reaches the configuration.
    let features = unsafe { &mut *BADGE_CONFIG.get() };
    f(&mut features[usize::from(feature.to_underlying())])
}

/// `GetBadgeClassConfiguration`: run `f` on the badge user configuration for a feature.
pub fn with_badge_class_configuration<R>(
    feature: GrfSpecFeature,
    f: impl FnOnce(&mut [BadgeClassConfigItem]) -> R,
) -> R {
    native_assert!(CONFIGURABLE_FEATURES.test(feature));
    with_items(feature, |config| f(config))
}

/// `AddBadgeClassesToConfiguration`: add current badge classes to user configuration.
pub(crate) fn add_badge_classes_to_configuration() {
    for (feature, _) in SECTIONS {
        with_items(feature, |config| {
            for badge in class_badges() {
                if badge.name() == STR_NULL {
                    continue;
                }
                if !badge.features().test(feature) {
                    continue;
                }

                if config.iter().any(|item| item.is_of(badge)) {
                    continue;
                }

                /* Not found, insert it. */
                config.push(BadgeClassConfigItem::of(badge));
            }
        });
    }
}

/// `ResetBadgeClassConfiguration`: reset badge class configuration for a feature.
pub fn reset_badge_class_configuration(feature: GrfSpecFeature) {
    native_assert!(feature < GrfSpecFeature::GSF_END);

    let named = class_badges().filter(|badge| badge.name() != STR_NULL);
    with_items(feature, |config| {
        config.clear();
        config.extend(named.map(BadgeClassConfigItem::of));
    });
}

/// `GetBadgeClassConfigItem`: get configuration for a badge class, and its sort order.
#[must_use]
pub fn get_badge_class_config_item(
    feature: GrfSpecFeature,
    class_badge: BadgeRef,
) -> (BadgeClassDisplay, usize) {
    if CONFIGURABLE_FEATURES.test(feature) {
        let found = with_badge_class_configuration(feature, |config| {
            let found = config.iter().position(|item| item.is_of(class_badge))?;
            /* Sort order is simply the position in the configuration list. */
            Some((config[found].display, found))
        });
        if let Some(found) = found {
            return found;
        }
    }

    (BadgeClassDisplay::DEFAULT, 0)
}

/// `BadgeClassLoadConfig`: load badge column preferences.
pub(crate) fn badge_class_load_config(ini: &IniLoadFile) {
    for (feature, section) in SECTIONS {
        with_items(feature, |config| {
            config.clear();

            let Some(group) = ini.group(section) else {
                return;
            };

            for item in group.items() {
                let mut display = BadgeClassDisplay::DEFAULT;

                if let Some(value) = item.value() {
                    let mut consumer = StringConsumer::new(value);
                    if consumer.read_char_if(b'?') {
                        display.show_filter = true;
                    }
                    if consumer.read_char_if(b'!') {
                        display.show_icon = false;
                    }
                    if let Some(value) = consumer.try_read_integer_base::<i32>(10) {
                        display.column = value.cast_unsigned();
                    }
                }

                config.push(BadgeClassConfigItem {
                    label: item.name.to_vec(),
                    display,
                });
            }
        });
    }
}

/// `BadgeClassSaveConfig`: save badge column preferences.
pub(crate) fn badge_class_save_config(ini: &mut IniLoadFile) {
    for (feature, section) in SECTIONS {
        let group = ini.get_or_create_group(section);
        group.items.clear();

        with_items(feature, |config| {
            for BadgeClassConfigItem { label, display } in config {
                let filter = if display.show_filter { "?" } else { "" };
                let icon = if display.show_icon { "" } else { "!" };
                let value = format(format_args!("{filter}{icon}{}", display.column));
                group.create_item(label).set_value(&value);
            }
        });
    }
}
