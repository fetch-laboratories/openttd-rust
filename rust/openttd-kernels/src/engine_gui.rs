/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What of `engine_gui.h` the core has: the pictures of engines in windows, which are
//! `DrawVehicleEngine` and the size of an engine's sprite, which the original has once for each
//! vehicle type; the name of an engine's category, for a news text; and the records of the lists
//! of engines that both languages use. They find their tables themselves, for the windows.
//! `engine_gui.rs` and `build_vehicle_gui.rs` of `openttd-gui` have the rest.

use crate::base_bitset_type::get_nth_set_bit;
use crate::cargo_type::{CargoArray, CargoType};
use crate::engine_type::{EngineDisplayFlags, EngineID};
use crate::geometry_type::Rect;
use crate::gfx_type::PaletteID;
use crate::group_type::GroupID;
use crate::math::clamp;
use crate::newgrf_vehicle::vehicle_resolver;
use crate::rail::get_rail_type_info;
use crate::rail_type::RailType;
use crate::road::get_road_type_info;
use crate::services::ffi_slice;
use crate::services_assert::{native_assert, not_reached};
use crate::sprites::PALETTE_CRASH;
use crate::strings_type::StringID;
use crate::table::strings::{STR_ENGINE_PREVIEW_AIRCRAFT, STR_ENGINE_PREVIEW_SHIP};
use crate::vehicle::EngineRef;
use crate::vehicle_base::VehicleSpriteSeq;
use crate::vehicle_type::{EngineImageType, VehicleType};
use crate::widget_type::{ScrollbarRef, WidgetRecord, WidgetRef};
use crate::zoom_func::un_scale_gui;
use std::ffi::c_void;

/// `GUIBadgeClasses *`: the badge classes of a list of engines, which a C++ window holds until
/// #1513 ports them. Rust only passes it on.
#[derive(Clone, Copy, Debug)]
pub struct GUIBadgeClassesPtr(pub(crate) *const c_void);

crate::abi::shared_records! {
    fn abi_record;
    /// `GUIEngineListItem`: an engine in a list of engines.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "GUIEngineListItem" ["engine_gui"] => pub struct GUIEngineListItem {
        /// Engine to display in build purchase list
        pub engine_id: EngineID => "EngineID",
        /// Variant group of the engine.
        pub variant_id: EngineID => "EngineID",
        /// Flags for toggling/drawing (un)folded status and controlling indentation.
        pub flags: EngineDisplayFlags => "EngineDisplayFlags",
        /// Display indentation level.
        pub indent: u8,
        /// Mask of level continuations.
        pub level_mask: u16,
    }
    /// `TestedEngineDetails`: extra information about refitted cargo and capacity.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "TestedEngineDetails" ["vehicle_gui"] => pub struct TestedEngineDetails {
        /// Refit cost
        pub cost: i64 => "Money",
        /// Cargo type
        pub cargo: CargoType => "CargoType",
        /// Cargo capacity
        pub capacity: u32,
        /// Mail capacity if available
        pub mail_capacity: u16,
        /// Capacities for all cargoes
        pub all_capacities: CargoArray => "CargoArray",
    }
    /// The arguments of `DrawEngineList`, from a C++ window.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDEngineList" ["engine_gui"] => pub struct NativeEngineList {
        /// What engines to draw
        pub eng_list: *const GUIEngineListItem => "const GUIEngineListItem *",
        /// Their number.
        pub eng_count: usize,
        /// Scrollbar of list.
        pub sb: *mut WidgetRecord => "OpenTTDNWidget *",
        /// The badge classes, which `DrawBadgeColumn` takes.
        pub badge_classes: *const c_void,
        /// `badge_classes.GetColumnWidths()`
        pub badge_column_widths: *const u32,
        /// Their number.
        pub badge_column_count: usize,
        /// The Rect of the list
        pub r: Rect => "Rect",
        /// what engine to highlight as selected, if any
        pub selected_id: EngineID => "EngineID",
        /// the group to list the engines of
        pub selected_group: GroupID => "GroupID",
        /// Type of vehicle (VEH_*)
        pub r#type: VehicleType => "VehicleType",
        /// Whether to show the amount of engines or not
        pub show_count: bool,
    }
    /// `VehicleCellSize`: dimensions of a cell in the purchase/depot windows.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "VehicleCellSize" ["vehicle_gui"] => pub struct VehicleCellSize {
        /// Vehicle cell height.
        pub height: u32,
        /// Extend of the cell to the left.
        pub extend_left: u32,
        /// Extend of the cell to the right.
        pub extend_right: u32,
    }
}

impl NativeEngineList {
    /// The classes of badges.
    #[must_use]
    pub const fn badge_classes(&self) -> GUIBadgeClassesPtr {
        GUIBadgeClassesPtr(self.badge_classes)
    }

    /// The scrollbar.
    ///
    /// # Panics
    /// There is none, which no C++ caller passes.
    #[must_use]
    pub fn scrollbar(&self) -> ScrollbarRef {
        ScrollbarRef(WidgetRef::from_ptr(self.sb).expect("a list has a scrollbar"))
    }

    /// The widths of the columns of badges.
    ///
    /// # Safety
    /// `badge_column_widths` are `badge_column_count` numbers that do not change while the result
    /// is used.
    #[expect(unsafe_code, reason = "a borrow of the caller's numbers")]
    #[must_use]
    pub unsafe fn badge_column_widths(&self) -> &[u32] {
        // SAFETY: The caller's contract.
        unsafe { ffi_slice(self.badge_column_widths, self.badge_column_count) }
    }
}

impl GUIEngineListItem {
    /// The constructor, which leaves the mask empty.
    #[must_use]
    pub const fn new(
        engine_id: EngineID,
        variant_id: EngineID,
        flags: EngineDisplayFlags,
        indent: u8,
    ) -> Self {
        Self {
            engine_id,
            variant_id,
            flags,
            indent,
            level_mask: 0,
        }
    }
}

/// `GetEngineCategoryName`: return the category of an engine: the string describing the category
/// ("road veh", "train". "airplane", or "ship") of the engine.
///
/// # Panics
/// A train has no rail type, in a build without assertions.
#[must_use]
pub fn get_engine_category_name(engine: EngineID) -> StringID {
    let e = EngineRef::get(engine);
    match e.r#type() {
        VehicleType::VEH_ROAD => get_road_type_info(e.road_veh_info().roadtype()).new_engine(),
        VehicleType::VEH_AIRCRAFT => STR_ENGINE_PREVIEW_AIRCRAFT,
        VehicleType::VEH_SHIP => STR_ENGINE_PREVIEW_SHIP,
        VehicleType::VEH_TRAIN => {
            let railtypes = e.rail_veh_info().railtypes();
            native_assert!(railtypes.any());
            let first = get_nth_set_bit(railtypes.base(), 0);
            let first = first.expect("an engine of a train has a rail type");
            get_rail_type_info(RailType::from_underlying(first)).new_loco()
        }
        _ => not_reached(),
    }
}

/// The arguments of `DrawVehicleEngine`, and of the original's function for each vehicle type.
#[derive(Clone, Copy, Debug)]
pub struct EnginePicture {
    /// Minimum horizontal position to use for drawing the engine
    pub left: i32,
    /// Maximum horizontal position to use for drawing the engine
    pub right: i32,
    /// Horizontal position to use for drawing the engine.
    pub preferred_x: i32,
    /// Vertical position to use for drawing the engine.
    pub y: i32,
    /// Engine to draw.
    pub engine: EngineID,
    /// Palette to use for drawing.
    pub pal: PaletteID,
    /// Context the sprite is used in.
    pub image_type: EngineImageType,
}

impl EnginePicture {
    /// Draw a sequence of the engine at a place, in the palette alone where the engine crashed.
    pub(crate) fn draw(&self, seq: &VehicleSpriteSeq, x: i32, y: i32) {
        seq.draw(x, y, self.pal, self.pal == PALETTE_CRASH);
    }

    /// Draw the engine's only sequence as close to the preferred place as its bounds allow, and
    /// return its horizontal position.
    pub(crate) fn draw_within(&self, seq: &VehicleSpriteSeq, y: i32) -> i32 {
        let rect = seq.get_bounds();
        let x = clamp(
            self.preferred_x,
            self.left.wrapping_sub(un_scale_gui(rect.left)),
            self.right.wrapping_sub(un_scale_gui(rect.right)),
        );
        self.draw(seq, x, y);
        x
    }
}

/// The size of the sprite of an engine heading west, or of both heads (used for lists).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineSpriteSize {
    /// The width of the sprite.
    pub width: u32,
    /// The height of the sprite.
    pub height: u32,
    /// Number of pixels to shift the sprite to the right.
    pub xoffs: i32,
    /// Number of pixels to shift the sprite downwards.
    pub yoffs: i32,
}

impl EngineSpriteSize {
    /// The size of a sequence with these bounds.
    pub(crate) fn of(rect: Rect) -> Self {
        Self {
            width: un_scale_gui(rect.width()).cast_unsigned(),
            height: un_scale_gui(rect.height()).cast_unsigned(),
            xoffs: un_scale_gui(rect.left),
            yoffs: un_scale_gui(rect.top),
        }
    }
}

/// `DrawVehicleEngine`: draw an engine.
pub fn draw_vehicle_engine(picture: &EnginePicture) {
    let s = vehicle_resolver();
    let e = crate::engine_capabilities::get(s.capabilities, picture.engine);

    match e.r#type() {
        VehicleType::VEH_TRAIN => crate::train::draw_train_engine(s, picture),
        VehicleType::VEH_ROAD => crate::road::draw_road_veh_engine(s, picture),
        VehicleType::VEH_SHIP => crate::ship_control::draw_ship_engine(s, picture),
        VehicleType::VEH_AIRCRAFT => crate::aircraft::draw_aircraft_engine(s, picture),
        _ => not_reached(),
    }
}

/// `GetTrainSpriteSize`, `GetRoadVehSpriteSize`, `GetShipSpriteSize` or `GetAircraftSpriteSize`, by
/// the engine's own type: get the size of the sprite of an engine heading west (used for lists).
///
/// `image_type` is the context the sprite is used in.
#[must_use]
pub fn get_engine_sprite_size(engine: EngineID, image_type: EngineImageType) -> EngineSpriteSize {
    let s = vehicle_resolver();
    let e = crate::engine_capabilities::get(s.capabilities, engine);

    match e.r#type() {
        VehicleType::VEH_TRAIN => crate::train::get_train_sprite_size(s, engine, image_type),
        VehicleType::VEH_ROAD => crate::road::get_road_veh_sprite_size(s, engine, image_type),
        VehicleType::VEH_SHIP => crate::ship_control::get_ship_sprite_size(s, engine, image_type),
        VehicleType::VEH_AIRCRAFT => {
            crate::aircraft::get_aircraft_sprite_size(s, engine, image_type)
        }
        _ => not_reached(),
    }
}

/// `DrawVehicleEngine`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_vehicle_engine(
    left: i32,
    right: i32,
    preferred_x: i32,
    y: i32,
    engine: u16,
    pal: PaletteID,
    image_type: EngineImageType,
) {
    draw_vehicle_engine(&EnginePicture {
        left,
        right,
        preferred_x,
        y,
        engine: EngineID::from_base(engine),
        pal,
        image_type,
    });
}

/// [`get_engine_sprite_size`], for the C++ windows, which need not initialize the results.
///
/// # Safety
/// `width`, `height`, `xoffs` and `yoffs` are aligned and valid for writes.
#[expect(unsafe_code, reason = "a C ABI export that stores its results")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_engine_sprite_size(
    engine: u16,
    width: *mut u32,
    height: *mut u32,
    xoffs: *mut i32,
    yoffs: *mut i32,
    image_type: EngineImageType,
) {
    let size = get_engine_sprite_size(EngineID::from_base(engine), image_type);
    // SAFETY: The caller's contract.
    unsafe {
        width.write(size.width);
        height.write(size.height);
        xoffs.write(size.xoffs);
        yoffs.write(size.yoffs);
    }
}

/// `GetEngineCategoryName`, for `news_gui.cpp`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_engine_category_name(engine: u16) -> u32 {
    get_engine_category_name(EngineID::from_base(engine)).base()
}
