/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the core needs of the pickers (`picker_gui.cpp`, `picker_func.h`): the favourites of each,
//! which the configuration loads and saves, with the other members of `PickerCallbacks` that keep
//! their value while no window is open. `openttd-gui/src/picker_gui.rs` has the windows.
//!
//! # Safety
//!
//! The game-state mutex serialises every access. The content of a [`Picker`] is borrowed inside this
//! module alone, by closures that reach no picker again, and what leaves it is a copy.

use crate::byte_strings::hex_as_array;
use crate::debug::format;
use crate::game_state::GameState;
use crate::ini_type::IniLoadFile;
use crate::newgrf_class::{ClassIndex, ClassSpec, NewGRFClass};
use crate::newgrf_object::{ObjectSpec, ObjectSpecRef};
use crate::newgrf_roadstop::RoadStopSpec;
use crate::newgrf_station::StationSpec;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;
use openttd_core::string_consumer::StringConsumer;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::marker::PhantomData;
use std::ops::Bound;

/// `PickerItem`: an item of a picker. Two with the same `grfid` and `local_id` are the same one, in
/// whatever place of the lists.
#[derive(Clone, Copy, Debug)]
pub struct PickerItem {
    /// The `NewGRF`, or 0.
    pub grfid: u32,
    /// The number of the item in the `NewGRF`.
    pub local_id: u16,
    /// The class of the item, or -1 if it is not loaded.
    pub class_index: i32,
    /// The place in the class, or -1.
    pub index: i32,
}

impl Ord for PickerItem {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.grfid, self.local_id).cmp(&(other.grfid, other.local_id))
    }
}
impl PartialOrd for PickerItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for PickerItem {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for PickerItem {}

/// `std::set<PickerItem>`.
pub type PickerItems = BTreeSet<PickerItem>;

/// `PickerWindow::PickerFilterModes`: which items a picker shows.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerFilterMode(u8);
crate::enum_type::impl_underlying!(PickerFilterMode, u8; from_underlying);
impl PickerFilterMode {
    /// Show all classes.
    pub const PFM_ALL: Self = Self(0);
    /// Show used types.
    pub const PFM_USED: Self = Self(1);
    /// Show saved types.
    pub const PFM_SAVED: Self = Self(2);
}

/// Bitmask of [`PickerFilterMode`]s.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerFilterModes(u8);
openttd_core::impl_enum_bitset!(PickerFilterModes, PickerFilterMode, u8; EMPTY, test, set, reset, flip);

/// `PickerWindow::PickerInvalidation`: what of a picker is out of date.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerInvalidation(u8);
impl PickerInvalidation {
    /// Refresh the class list.
    pub const Class: Self = Self(0);
    /// Refresh the type list.
    pub const Type: Self = Self(1);
    /// Update scroll positions.
    pub const Position: Self = Self(2);
    /// Validate selected item.
    pub const Validate: Self = Self(3);
    /// Update filter state.
    pub const Filter: Self = Self(4);
}

/// `PickerWindow::PickerInvalidations`, the data of `OnInvalidateData` of a picker.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerInvalidations(u8);
crate::strong_typedef_type::impl_base!(PickerInvalidations, u8);
openttd_core::impl_enum_bitset!(
    PickerInvalidations, PickerInvalidation, u8;
    EMPTY, from_element, test, set
);
impl PickerInvalidations {
    /// `PICKER_INVALIDATION_ALL`: everything but the state of the filter.
    pub const PICKER_INVALIDATION_ALL: Self = Self::from_element(PickerInvalidation::Class)
        .set(PickerInvalidation::Type)
        .set(PickerInvalidation::Position)
        .set(PickerInvalidation::Validate);
}

/// The members of `PickerCallbacks` that change.
#[derive(Debug)]
struct PickerState {
    /// Which items the picker shows.
    mode: PickerFilterModes,
    /// Previously adjusted height.
    preview_height: i32,
    /// Set of items used in the current game by the current company.
    used: PickerItems,
    /// Set of saved favourite items.
    saved: PickerItems,
}

/// The state of one picker, which lasts from window to window.
#[derive(Debug)]
pub struct Picker {
    /// Ini Group for saving favourites.
    ini_group: &'static [u8],
    state: GameState<PickerState>,
}

/// The picker of objects.
pub static OBJECT_PICKER: Picker = Picker::new(b"fav_objects");

/// `StationPickerCallbacks`: the picker of rail stations.
pub static STATION_PICKER: Picker = Picker::new(b"fav_stations");

/// `WaypointPickerCallbacks`: the picker of rail waypoints.
pub static WAYPOINT_PICKER: Picker = Picker::new(b"fav_waypoints");

/// `RoadStopPickerCallbacks<RoadStopType::Bus>`: the picker of bus stations.
pub static BUS_PICKER: Picker = Picker::new(b"fav_passenger_roadstops");

/// `RoadStopPickerCallbacks<RoadStopType::Truck>`: the picker of lorry stations.
pub static TRUCK_PICKER: Picker = Picker::new(b"fav_freight_roadstops");

/// `RoadWaypointPickerCallbacks`: the picker of road waypoints.
pub static ROAD_WAYPOINT_PICKER: Picker = Picker::new(b"fav_road_waypoints");

/// The picker of houses.
pub static HOUSE_PICKER: Picker = Picker::new(b"fav_houses");

impl Picker {
    /// `PickerCallbacks(ini_group)`.
    const fn new(ini_group: &'static [u8]) -> Self {
        Self {
            ini_group,
            state: GameState::new(PickerState {
                mode: PickerFilterModes::EMPTY,
                preview_height: 0,
                used: BTreeSet::new(),
                saved: BTreeSet::new(),
            }),
        }
    }

    /// Borrow the state for a closure of this module, none of which reaches a picker again.
    #[expect(unsafe_code, reason = "borrows the serialised state for one closure")]
    fn with<R>(&self, f: impl FnOnce(&mut PickerState) -> R) -> R {
        // SAFETY: The module's contract.
        f(unsafe { &mut *self.state.get() })
    }

    /// `mode`: which items the picker shows.
    #[must_use]
    pub fn mode(&self) -> PickerFilterModes {
        self.with(|state| state.mode)
    }

    /// Store `mode`.
    pub fn set_mode(&self, mode: PickerFilterModes) {
        self.with(|state| state.mode = mode);
    }

    /// `preview_height`: previously adjusted height.
    #[must_use]
    pub fn preview_height(&self) -> i32 {
        self.with(|state| state.preview_height)
    }

    /// Store `preview_height`.
    pub fn set_preview_height(&self, preview_height: i32) {
        self.with(|state| state.preview_height = preview_height);
    }

    /// Replace `used`, the items used in the current game by the current company.
    pub fn set_used(&self, used: PickerItems) {
        self.with(|state| state.used = used);
    }

    /// `saved = update(saved)`. The favourites are none while `update` runs.
    pub fn update_saved(&self, update: impl FnOnce(&PickerItems) -> PickerItems) {
        let saved = self.with(|state| std::mem::take(&mut state.saved));
        let saved = update(&saved);
        self.with(|state| state.saved = saved);
    }

    /// Make an item a favourite, or no favourite if it is one.
    pub fn toggle_saved(&self, item: PickerItem) {
        self.with(|state| {
            if !state.saved.remove(&item) {
                state.saved.insert(item);
            }
        });
    }

    /// `used.contains(item)`.
    #[must_use]
    pub fn is_used(&self, item: &PickerItem) -> bool {
        self.with(|state| state.used.contains(item))
    }

    /// `saved.contains(item)`.
    #[must_use]
    pub fn is_saved(&self, item: &PickerItem) -> bool {
        self.with(|state| state.saved.contains(item))
    }

    /// `used.size()`.
    #[must_use]
    pub fn count_used(&self) -> usize {
        self.with(|state| state.used.len())
    }

    /// `saved.size()`.
    #[must_use]
    pub fn count_saved(&self) -> usize {
        self.with(|state| state.saved.len())
    }

    /// The items of `used` in their order, each copied when it is reached.
    pub fn iterate_used(&self) -> impl Iterator<Item = PickerItem> {
        self.iterate(|state| &state.used)
    }

    /// The items of `saved` in their order, each copied when it is reached.
    pub fn iterate_saved(&self) -> impl Iterator<Item = PickerItem> {
        self.iterate(|state| &state.saved)
    }

    /// The items of a set, each found behind the one before, so that no borrow lasts between them.
    fn iterate(&self, set: fn(&PickerState) -> &PickerItems) -> impl Iterator<Item = PickerItem> {
        let after = move |from| {
            self.with(|state| set(state).range((from, Bound::Unbounded)).next().copied())
        };
        std::iter::successors(after(Bound::Unbounded), move |&item| {
            after(Bound::Excluded(item))
        })
    }

    /// `PickerLoadConfig(ini, callbacks)`: load favourites of a picker from config.
    fn load_config(&self, ini: &IniLoadFile) {
        let Some(group) = ini.group(self.ini_group) else {
            return;
        };

        self.with(|state| {
            state.saved.clear();
            for item in group.items() {
                let str: &[u8] = &item.name;

                /* Try reading "<grfid>|<localid>" */
                let Some(grfid_pos) = str.iter().position(|&c| c == b'|') else {
                    continue;
                };

                let mut grfid_buf = [0; 4];
                if !hex_as_array(&str[..grfid_pos], &mut grfid_buf) {
                    continue;
                }

                let mut consumer = StringConsumer::new(&str[grfid_pos + 1..]);
                if let Some(local_id) = consumer.try_read_integer_base::<u16>(10)
                    && !consumer.any_bytes_left()
                {
                    state.saved.insert(PickerItem {
                        grfid: u32::from_le_bytes(grfid_buf),
                        local_id,
                        class_index: 0,
                        index: 0,
                    });
                }
            }
        });
    }

    /// `PickerSaveConfig(ini, callbacks)`: save favourites of a picker to config.
    fn save_config(&self, ini: &mut IniLoadFile) {
        let group = ini.get_or_create_group(self.ini_group);
        group.items.clear();

        self.with(|state| {
            for item in &state.saved {
                let grfid = item.grfid.swap_bytes();
                group.create_item(&format(format_args!("{grfid:08X}|{}", item.local_id)));
            }
        });
    }
}

/// `PickerLoadConfig`: load favourites of all pickers from config. `native` loads those of the
/// pickers that are still C++, of which none is left.
pub(crate) fn picker_load_config(ini: &IniLoadFile, native: impl FnOnce(&IniLoadFile)) {
    OBJECT_PICKER.load_config(ini);
    STATION_PICKER.load_config(ini);
    WAYPOINT_PICKER.load_config(ini);
    native(ini);
    BUS_PICKER.load_config(ini);
    TRUCK_PICKER.load_config(ini);
    ROAD_WAYPOINT_PICKER.load_config(ini);
    HOUSE_PICKER.load_config(ini);
}

/// `PickerSaveConfig`: save favourites of all pickers to config.
///
/// A group that the file has not yet goes behind the others, so new groups have the order in which
/// the original's pickers register: that of its files in the build, and of the pickers in each.
pub(crate) fn picker_save_config(ini: &mut IniLoadFile, native: impl FnOnce(&mut IniLoadFile)) {
    OBJECT_PICKER.save_config(ini);
    STATION_PICKER.save_config(ini);
    WAYPOINT_PICKER.save_config(ini);
    native(ini);
    BUS_PICKER.save_config(ini);
    TRUCK_PICKER.save_config(ini);
    ROAD_WAYPOINT_PICKER.save_config(ini);
    HOUSE_PICKER.save_config(ini);
}

/// `InvalidateAllPickerWindows`.
pub(crate) fn invalidate_all_picker_windows() {
    for cls in [
        WindowClass::WC_BUS_STATION,
        WindowClass::WC_TRUCK_STATION,
        WindowClass::WC_SELECT_STATION,
        WindowClass::WC_BUILD_WAYPOINT,
        WindowClass::WC_BUILD_OBJECT,
        WindowClass::WC_BUILD_HOUSE,
    ] {
        let all = PickerInvalidations::PICKER_INVALIDATION_ALL.base();
        invalidate_window_classes_data(cls, all.into(), false);
    }
}

/// `PickerCallbacksNewGRFClass<T>`: the answers of a picker whose class system is based on
/// `NewGRFClass`, for the specs of one kind.
#[derive(Clone, Copy, Debug)]
pub struct NewGRFClassItems {
    /// `HasClassChoice`.
    pub has_class_choice: fn() -> bool,
    /// `GetClassCount`.
    pub get_class_count: fn() -> i32,
    /// `GetTypeCount(cls_id)`.
    pub get_type_count: fn(i32) -> i32,
    /// `GetPickerItem(cls_id, id)`.
    pub get_picker_item: fn(i32, i32) -> PickerItem,
    /// `UpdateSavedItems(src)`.
    pub update_saved_items: fn(&PickerItems) -> PickerItems,
}

/// Those of the objects.
pub static OBJECT_CLASS_ITEMS: NewGRFClassItems = ItemsOf::<ObjectSpec>::ITEMS;

/// Those of the rail stations and rail waypoints.
pub static STATION_CLASS_ITEMS: NewGRFClassItems = ItemsOf::<StationSpec>::ITEMS;

/// Those of the road stops and road waypoints.
pub static ROADSTOP_CLASS_ITEMS: NewGRFClassItems = ItemsOf::<RoadStopSpec>::ITEMS;

/// The functions of [`NewGRFClassItems`] for one kind of spec.
struct ItemsOf<T>(PhantomData<T>);

/// `static_cast<typename T::index_type>(cls_id)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GetClassIndex casts the int to the enum of the class"
)]
pub(crate) fn class_index_of<T: ClassSpec>(cls_id: i32) -> T::Index {
    T::Index::from_index(cls_id as u16)
}

impl ObjectSpecRef {
    /// `GetPickerItem(spec)`.
    #[must_use]
    pub fn picker_item(self) -> PickerItem {
        ItemsOf::<ObjectSpec>::item_of(self.as_ptr())
    }
}

impl<T: ClassSpec> ItemsOf<T> {
    const ITEMS: NewGRFClassItems = NewGRFClassItems {
        has_class_choice: || NewGRFClass::<T>::get_ui_class_count() > 1,
        get_class_count: || NewGRFClass::<T>::get_class_count().cast_signed(),
        get_type_count: |cls_id| {
            let class = NewGRFClass::<T>::get(class_index_of::<T>(cls_id));
            class.get_spec_count().cast_signed()
        },
        get_picker_item: Self::get_picker_item,
        update_saved_items: Self::update_saved_items,
    };

    /// `GetPickerItem(spec)` of a spec that is not null.
    fn item_of(spec: *const T) -> PickerItem {
        PickerItem {
            grfid: T::grfid(spec),
            local_id: T::local_id(spec),
            class_index: T::class_index(spec).index().into(),
            index: T::index(spec).into(),
        }
    }

    /// `GetPickerItem(cls_id, id)`.
    fn get_picker_item(class_index: i32, index: i32) -> PickerItem {
        let class = NewGRFClass::<T>::get(class_index_of::<T>(class_index));
        let spec = class.get_spec(index.cast_unsigned());
        if spec.is_null() {
            return PickerItem {
                grfid: 0,
                local_id: 0,
                class_index,
                index,
            };
        }
        Self::item_of(spec)
    }

    /// `UpdateSavedItems`.
    fn update_saved_items(src: &PickerItems) -> PickerItems {
        let update = |item: &PickerItem| {
            let spec = NewGRFClass::<T>::get_by_grf(item.grfid, item.local_id);
            if spec.is_null() {
                PickerItem {
                    class_index: -1,
                    index: -1,
                    ..*item
                }
            } else {
                Self::item_of(spec)
            }
        };
        src.iter().map(update).collect()
    }
}
