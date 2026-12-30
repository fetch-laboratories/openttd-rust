/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The picker of houses (`town_gui.cpp`). The other windows of that file are still C++ (#1514).
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone, by
//! one load or store of a member each.

use crate::picker_gui::{
    HasPicker, PCWHK_FOCUS_FILTER_BOX, PickerCallbacks, PickerTimers, PickerWindow,
    invalidate_picker_data, make_picker_class_widgets, make_picker_type_widgets,
    picker_invalidations,
};
use openttd_core::bitmath_func::{find_first_bit, gb, has_bit, set_bit8};
use openttd_kernels::cargo_type::{CargoTypes, is_valid_cargo_type};
use openttd_kernels::cargotype::TownProductionEffect;
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    BadgeSpan, CalendarTime, CalendarYear, CmdPlaceHouse, CommandCallback, EventState, GameState,
    HOUSE_PICKER, HighLightStyle, Hotkey, HotkeyList, IntervalTimer, NWidgetPart, PAL_NONE, Picker,
    PickerInvalidation, PickerInvalidations, PickerItem, PickerItems, Point, PostedCommand, Rect,
    RustWindowDesc, SPR_CURSOR_TOWN, TextStyle, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, allocate_window_desc_front, build_cargo_acceptance_string,
    building_house_id_counts, draw_house_in_gui, draw_string_multi_line,
    get_accepted_cargo_of_house, get_cargo_translation, get_house_callback_of_prototype,
    get_house_name, get_string, new_window, reset_object_to_place, set_object_to_place_wnd,
    set_tile_select_size, settings_game, snd_click_beep, town_production_cargoes,
};
use openttd_kernels::house::{
    BuildingFlag, HouseExtraFlag, HouseSpecRef, HouseZone, HouseZones, NUM_HOUSE_ZONES,
    get_climate_mask_for_landscape,
};
use openttd_kernels::house_type::HouseID;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_callbacks::{
    CALLBACK_FAILED, CALLBACK_HOUSEPRODCARGO_END, CallbackID, HouseCallbackMask,
};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_BUILD_HOUSE, STR_HOUSE_PICKER_CAPTION, STR_HOUSE_PICKER_CARGO_ACCEPTED,
    STR_HOUSE_PICKER_CARGO_PRODUCED, STR_HOUSE_PICKER_CLASS_ZONE1, STR_HOUSE_PICKER_CLASS_ZONE2,
    STR_HOUSE_PICKER_CLASS_ZONE3, STR_HOUSE_PICKER_CLASS_ZONE4, STR_HOUSE_PICKER_CLASS_ZONE5,
    STR_HOUSE_PICKER_NAME, STR_HOUSE_PICKER_POPULATION, STR_HOUSE_PICKER_PROTECT,
    STR_HOUSE_PICKER_PROTECT_TOOLTIP, STR_HOUSE_PICKER_REPLACE, STR_HOUSE_PICKER_REPLACE_TOOLTIP,
    STR_HOUSE_PICKER_SIZE, STR_HOUSE_PICKER_YEARS, STR_HOUSE_PICKER_YEARS_ANY,
    STR_HOUSE_PICKER_YEARS_FROM, STR_HOUSE_PICKER_YEARS_UNTIL, STR_PICKER_HOUSE_CLASS_TOOLTIP,
    STR_PICKER_HOUSE_TYPE_TOOLTIP, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, nwidget_id, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding_rect, set_pip, set_string_tip,
};
use openttd_kernels::widgets::{WID_BH_INFO, WID_BH_PROTECT_TOGGLE, WID_BH_REPLACE_TOGGLE};
use std::cell::Cell;

/// What the picker of houses keeps from window to window: the static members of
/// `HousePickerCallbacks` and `BuildHouseWindow`, and the masks of the one instance of the former.
struct HouseGui {
    /// `climate_mask`: the zones of the current landscape.
    climate_mask: Cell<HouseZones>,
    /// `class_mask`: mask of available 'classes'.
    class_mask: Cell<u8>,
    /// `sel_class`: currently selected 'class'.
    class: Cell<i32>,
    /// `sel_type`: currently selected `HouseID`.
    r#type: Cell<i32>,
    /// `sel_view`: currently selected 'view'. This is not controllable as its based on random data.
    view: Cell<i32>,
    /// `house_protected`: whether the next house is protected from the town upgrading it.
    house_protected: Cell<bool>,
    /// `replace`: whether the next house replaces an existing one.
    replace: Cell<bool>,
}

static HOUSE_GUI: GameState<HouseGui> = GameState::new(HouseGui {
    climate_mask: Cell::new(HouseZones::from_base(0)),
    class_mask: Cell::new(0),
    class: Cell::new(0),
    r#type: Cell::new(0),
    view: Cell::new(0),
    house_protected: Cell::new(false),
    replace: Cell::new(false),
});

/// The state of the picker, whose members are loaded and stored one by one.
#[expect(unsafe_code, reason = "names the module's static")]
fn house_gui() -> &'static HouseGui {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*HOUSE_GUI.get() }
}

/// `HouseSpec::Get(id)` of a type of the picker.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original passes the int to HouseSpec::Get, which takes a HouseID"
)]
fn get_house_spec(id: i32) -> HouseSpecRef {
    HouseSpecRef::get(id as HouseID)
}

/* Houses do not have classes like NewGRFClass. We'll make up fake classes based on town zone
 * availability instead. */
/// `zone_names`.
const ZONE_NAMES: [StringID; NUM_HOUSE_ZONES as usize] = [
    STR_HOUSE_PICKER_CLASS_ZONE1,
    STR_HOUSE_PICKER_CLASS_ZONE2,
    STR_HOUSE_PICKER_CLASS_ZONE3,
    STR_HOUSE_PICKER_CLASS_ZONE4,
    STR_HOUSE_PICKER_CLASS_ZONE5,
];

/// `GetHouseZoneFromClassId`.
const fn get_house_zone_from_class_id(cls_id: i32) -> Option<HouseZone> {
    match cls_id {
        0 => Some(HouseZone::TownEdge),
        1 => Some(HouseZone::TownOutskirt),
        2 => Some(HouseZone::TownOuterSuburb),
        3 => Some(HouseZone::TownInnerSuburb),
        4 => Some(HouseZone::TownCentre),
        _ => None,
    }
}

/// `GetClassIdFromHouseZone`.
fn get_class_id_from_house_zone(zones: HouseZones) -> i32 {
    let zones = zones & HouseZones::HZ_ZONE_ALL;
    i32::from(find_first_bit(zones.base().into())) - i32::from(HouseZone::TownEdge.to_underlying())
}

/// `HousePickerCallbacks`.
struct HousePickerCallbacks;

impl HousePickerCallbacks {
    /// `SetClimateMask`: set climate mask for filtering buildings from current landscape.
    fn set_climate_mask(&self) {
        let landscape = settings_game().game_creation.landscape.get();
        let climate_mask = get_climate_mask_for_landscape(landscape);
        house_gui().climate_mask.set(climate_mask);

        /* In some cases, not all 'classes' (house zones) have distinct houses, so we need to disable those.
         * As we need to check all types, and this cannot change with the picker window open, pre-calculate it.
         * This loop calls GetTypeName() instead of directly checking properties so that there is no discrepancy. */
        house_gui().class_mask.set(0);
        for (cls_id, bit) in (0..self.get_class_count()).zip(0..) {
            let mut types = 0..self.get_type_count(cls_id);
            if types.any(|id| self.get_type_name(cls_id, id) != StringID::INVALID_STRING_ID) {
                let mut class_mask = house_gui().class_mask.get();
                set_bit8(&mut class_mask, bit);
                house_gui().class_mask.set(class_mask);
            }
        }
    }

    /// The spec of a house that is offered in a class.
    fn get_offered_spec(cls_id: i32, id: i32) -> Option<HouseSpecRef> {
        let spec = get_house_spec(id);
        if !spec.enabled() {
            return None;
        }
        let availability = spec.building_availability();
        if !availability.any(house_gui().climate_mask.get()) {
            return None;
        }
        let in_class = |cls_id| {
            get_house_zone_from_class_id(cls_id).is_some_and(|zone| availability.test(zone))
        };
        if !in_class(cls_id) {
            return None;
        }
        /* Don't include if it's already included in an earlier zone. */
        if (0..cls_id).any(in_class) {
            return None;
        }

        Some(spec)
    }
}

impl PickerCallbacks for HousePickerCallbacks {
    fn picker(&self) -> &'static Picker {
        &HOUSE_PICKER
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_HOUSES
    }

    fn get_class_tooltip(&self) -> StringID {
        STR_PICKER_HOUSE_CLASS_TOOLTIP
    }
    fn get_type_tooltip(&self) -> StringID {
        STR_PICKER_HOUSE_TYPE_TOOLTIP
    }
    fn is_active(&self) -> bool {
        true
    }

    fn has_class_choice(&self) -> bool {
        true
    }
    fn get_class_count(&self) -> i32 {
        NUM_HOUSE_ZONES.cast_signed()
    }

    fn close(&self, _data: i32) {
        reset_object_to_place();
    }

    fn get_selected_class(&self) -> i32 {
        house_gui().class.get()
    }
    fn set_selected_class(&self, id: i32) {
        house_gui().class.set(id);
    }

    fn get_class_name(&self, id: i32) -> StringID {
        let class_mask = house_gui().class_mask.get();
        let mut names = (0..).zip(0_u8..).zip(ZONE_NAMES);
        names
            .find(|&((cls_id, bit), _)| cls_id == id && has_bit(class_mask, bit))
            .map_or(StringID::INVALID_STRING_ID, |(_, name)| name)
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        if cls_id < self.get_class_count() {
            i32::try_from(HouseSpecRef::count()).expect("there are at most NUM_HOUSES specs")
        } else {
            0
        }
    }

    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        let spec = get_house_spec(id);
        if !spec.has_grf_file() {
            return PickerItem {
                grfid: 0,
                local_id: spec.index(),
                class_index: cls_id,
                index: id,
            };
        }
        PickerItem {
            grfid: spec.grfid(),
            local_id: spec.local_id(),
            class_index: cls_id,
            index: id,
        }
    }

    fn get_selected_type(&self) -> i32 {
        house_gui().r#type.get()
    }
    fn set_selected_type(&self, id: i32) {
        house_gui().r#type.set(id);
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        Self::get_offered_spec(cls_id, id).map_or(StringID::INVALID_STRING_ID, get_house_name)
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        Self::get_offered_spec(cls_id, id).map_or(BadgeSpan::EMPTY, HouseSpecRef::badges)
    }

    fn is_type_available(&self, _cls_id: i32, id: i32) -> bool {
        get_house_spec(id).enabled()
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "DrawHouseInGUI takes the int as a HouseID"
    )]
    fn draw_type(&self, x: i32, y: i32, _cls_id: i32, id: i32) {
        draw_house_in_gui(x, y, id as HouseID, house_gui().view.get());
    }

    fn used_items(&self) -> PickerItems {
        let used = (0..).zip(building_house_id_counts());
        let used = used.filter(|&(_, count)| count != 0);
        used.map(|(house, _): (HouseID, _)| {
            let hs = HouseSpecRef::get(house);
            PickerItem {
                grfid: 0,
                local_id: house,
                class_index: get_class_id_from_house_zone(hs.building_availability()),
                index: house.into(),
            }
        })
        .collect()
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        let update = |item: &PickerItem| {
            let hs = if item.grfid == 0 {
                Some((HouseSpecRef::get(item.local_id), item.local_id))
            } else {
                /* Search for spec by grfid and local index. */
                HouseSpecRef::iterate()
                    .find(|spec| spec.grfid() == item.grfid && spec.local_id() == item.local_id)
                    .map(|spec| (spec, spec.index()))
            };
            let Some((hs, index)) = hs else {
                /* Not preset, hide from UI. */
                return PickerItem {
                    class_index: -1,
                    index: -1,
                    ..*item
                };
            };
            PickerItem {
                class_index: get_class_id_from_house_zone(hs.building_availability()),
                index: index.into(),
                ..*item
            }
        };
        src.iter().map(update).collect()
    }
}

/// `GetProducedCargoOfHouse`: get the cargo types produced by a house.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetCargoTranslation takes the 7 bits as a uint8_t"
)]
fn get_produced_cargo_of_house(hs: HouseSpecRef) -> CargoTypes {
    let mut produced = CargoTypes::from_base(0);
    if hs.callback_mask().test(HouseCallbackMask::ProduceCargo) {
        for i in 0..256 {
            let callback =
                get_house_callback_of_prototype(hs, CallbackID::CBID_HOUSE_PRODUCE_CARGO, i);

            if callback == CALLBACK_FAILED || callback == CALLBACK_HOUSEPRODCARGO_END {
                break;
            }

            let callback = u32::from(callback);
            let cargo = get_cargo_translation(gb(callback, 8, 7) as u8, hs.grf_file(), false);
            if !is_valid_cargo_type(cargo) {
                continue;
            }

            let amt = gb(callback, 0, 8);
            if amt == 0 {
                continue;
            }

            produced.set_bit(cargo);
        }
    } else {
        /* Cargo is not controlled by NewGRF, town production effect is used instead. */
        for effect in [
            TownProductionEffect::TPE_PASSENGERS,
            TownProductionEffect::TPE_MAIL,
        ] {
            for cs in town_production_cargoes(effect).iter() {
                produced.set_bit(cs.index());
            }
        }
    }
    produced
}

/// `GetHouseYear`: get a date range string for house availability year, from the earliest to the
/// latest year the house can be built.
fn get_house_year(min_year: CalendarYear, max_year: CalendarYear) -> Vec<u8> {
    let year = |year: CalendarYear| Integer(i64::from(year.base()).cast_unsigned());
    if min_year == CalendarTime::MIN_YEAR {
        if max_year == CalendarTime::MAX_YEAR {
            return get_string(STR_HOUSE_PICKER_YEARS_ANY, []);
        }
        return get_string(STR_HOUSE_PICKER_YEARS_UNTIL, [year(max_year)]);
    }
    if max_year == CalendarTime::MAX_YEAR {
        return get_string(STR_HOUSE_PICKER_YEARS_FROM, [year(min_year)]);
    }
    get_string(STR_HOUSE_PICKER_YEARS, [year(min_year), year(max_year)])
}

/// `GetHouseInformation`: get information string for a house.
fn get_house_information(hs: HouseSpecRef) -> Vec<u8> {
    let name = Integer(get_house_name(hs).base().into());
    let mut lines = vec![
        get_string(STR_HOUSE_PICKER_NAME, [name]),
        get_string(
            STR_HOUSE_PICKER_POPULATION,
            [Integer(hs.population().into())],
        ),
        get_house_year(hs.min_year(), hs.max_year()),
    ];

    let mut size = 0_u32;
    let flags = hs.building_flags();
    for (flag, tiles) in [
        (BuildingFlag::Size1x1, 0x11),
        (BuildingFlag::Size2x1, 0x21),
        (BuildingFlag::Size1x2, 0x12),
        (BuildingFlag::Size2x2, 0x22),
    ] {
        if flags.test(flag) {
            size = tiles;
        }
    }
    let tiles = |place| Integer(gb(size, place, 4).into());
    lines.push(get_string(STR_HOUSE_PICKER_SIZE, [tiles(0), tiles(4)]));

    let accepted = get_accepted_cargo_of_house(hs);
    lines.extend(build_cargo_acceptance_string(
        &accepted,
        STR_HOUSE_PICKER_CARGO_ACCEPTED,
    ));

    let produced = get_produced_cargo_of_house(hs);
    if produced.base() != 0 {
        lines.push(get_string(
            STR_HOUSE_PICKER_CARGO_PRODUCED,
            [Integer(produced.base())],
        ));
    }

    lines.join(&b'\n')
}

/// `BuildHouseWindow`.
struct BuildHouseWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
    house_info: WindowCell<Vec<u8>>,
    _view_refresh_interval: IntervalTimer<Self>,
}

impl HasPicker for BuildHouseWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildHouseWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &BUILD_HOUSE_DESC,
            |w| Self {
                picker: PickerWindow::new(&HousePickerCallbacks),
                _timers: PickerTimers::new(w),
                house_info: WindowCell::new(Vec::new()),
                _view_refresh_interval: IntervalTimer::new(w, 2500, |_, w, _| {
                    /* There are four different 'views' that are random based on house tile position. As this is not
                     * user-controllable, instead we automatically cycle through them. */
                    house_gui().view.set((house_gui().view.get() + 1) % 4);
                    w.set_dirty();
                }),
            },
            |this, w| {
                HousePickerCallbacks.set_climate_mask();
                this.picker.construct_window::<Self>(w, window_number);
            },
        )
    }

    /// `UpdateSelectSize`. The original's branch for no spec is never taken: each house has one.
    fn update_select_size(w: WindowRef, spec: HouseSpecRef) {
        let mode = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);
        set_object_to_place_wnd(SPR_CURSOR_TOWN, PAL_NONE, mode, w);
        let flags = spec.building_flags();
        if flags.test(BuildingFlag::Size2x2) {
            set_tile_select_size(2, 2);
        } else if flags.test(BuildingFlag::Size2x1) {
            set_tile_select_size(2, 1);
        } else if flags.test(BuildingFlag::Size1x2) {
            set_tile_select_size(1, 2);
        } else if flags.test(BuildingFlag::Size1x1) {
            set_tile_select_size(1, 1);
        }
    }
}

/// `BuildHouseWindow::hotkeys`.
static BUILD_HOUSE_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildhouse",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    None,
);

impl WindowHandler for BuildHouseWindow {
    fn on_init(&self, w: WindowRef) {
        invalidate_picker_data(w, PickerInvalidations::PICKER_INVALIDATION_ALL);
        self.picker.on_init(w);
    }

    fn close(&self, w: WindowRef, data: i32) {
        self.picker.close(w, data);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        self.picker.update_widget_size(widget, size);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        self.picker.get_widget_string(widget, stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_BH_INFO {
            self.house_info.with(|house_info| {
                if !house_info.is_empty() {
                    draw_string_multi_line(r, house_info, TextStyle::DEFAULT);
                }
            });
        } else {
            self.picker.draw_widget(w, r, widget);
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        self.picker
            .on_dropdown_select(w, widget, index, click_result);
    }

    fn on_resize(&self, w: WindowRef) {
        self.picker.on_resize(w);
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        self.picker.on_hotkey(w, hotkey)
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        self.picker.on_editbox_changed(w, widget);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BH_PROTECT_TOGGLE => {
                house_gui()
                    .house_protected
                    .set(!house_gui().house_protected.get());
                w.set_widget_lowered_state(
                    WID_BH_PROTECT_TOGGLE,
                    house_gui().house_protected.get(),
                );

                snd_click_beep();
                w.set_dirty();
            }

            WID_BH_REPLACE_TOGGLE => {
                house_gui().replace.set(!house_gui().replace.get());
                w.set_widget_lowered_state(WID_BH_REPLACE_TOGGLE, house_gui().replace.get());

                snd_click_beep();
                w.set_dirty();
            }

            _ => self.picker.on_click(w, pt, widget),
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        self.picker.on_invalidate_data(w, data, gui_scope);
        if !gui_scope {
            return;
        }

        let spec = get_house_spec(house_gui().r#type.get());

        if picker_invalidations(data).test(PickerInvalidation::Position) {
            Self::update_select_size(w, spec);
            let house_info = if spec.enabled() {
                get_house_information(spec)
            } else {
                Vec::new()
            };
            self.house_info.with_mut(|info| *info = house_info);
        }

        /* If house spec already has the protected flag, handle it automatically and disable the buttons. */
        let hasflag = spec.extra_flags().test(HouseExtraFlag::BuildingIsProtected);
        if hasflag {
            house_gui().house_protected.set(true);
        }

        let gui = house_gui();
        w.set_widget_lowered_state(WID_BH_PROTECT_TOGGLE, gui.house_protected.get());
        w.set_widget_lowered_state(WID_BH_REPLACE_TOGGLE, gui.replace.get());

        w.set_widget_disabled_state(WID_BH_PROTECT_TOGGLE, hasflag);
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let gui = house_gui();
        CmdPlaceHouse {
            tile,
            house: get_house_spec(gui.r#type.get()).index(),
            is_protected: gui.house_protected.get(),
            replace: gui.replace.get(),
        }
        .post(
            STR_ERROR_CAN_T_BUILD_HOUSE,
            CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
        );
    }
}

/// `WidgetDimensions::unscaled.vsep_picker`, as `SetPIP` takes it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the distance to uint8_t"
)]
const VSEP_PICKER: u8 = WidgetDimensions::UNSCALED.vsep_picker as u8;

/// `_nested_build_house_widgets`: nested widget definition for the house picker.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_HOUSE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_HOUSE_PICKER_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_function(|| Some(make_picker_class_widgets())),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, VSEP_PICKER, 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BH_INFO), set_fill(1, 1), set_minimal_text_lines(10, 0, FontSize::FS_NORMAL),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BH_PROTECT_TOGGLE), set_minimal_size(60, 12), set_string_tip(STR_HOUSE_PICKER_PROTECT, STR_HOUSE_PICKER_PROTECT_TOOLTIP),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BH_REPLACE_TOGGLE), set_minimal_size(60, 12), set_string_tip(STR_HOUSE_PICKER_REPLACE, STR_HOUSE_PICKER_REPLACE_TOOLTIP),
                end_container(),
            end_container(),
        end_container(),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_build_house_desc`.
pub(crate) static BUILD_HOUSE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_house",
    (0, 0),
    WindowClass::WC_BUILD_HOUSE,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_HOUSE_WIDGETS,
)
.with_hotkeys(&BUILD_HOUSE_HOTKEYS);

/// `ShowBuildHousePicker`, whose callers give no parent.
pub(crate) fn show_build_house_picker() {
    let number = WindowNumber::from_base(0);
    allocate_window_desc_front(&BUILD_HOUSE_DESC, number, BuildHouseWindow::open);
}
