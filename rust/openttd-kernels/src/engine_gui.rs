/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The pictures of engines in windows (`engine_gui.h`): `DrawVehicleEngine`, and the size of an
//! engine's sprite, which the original has once for each vehicle type. They find their tables
//! themselves, for the windows.

use crate::engine_type::EngineID;
use crate::geometry_type::Rect;
use crate::gfx_type::PaletteID;
use crate::math::clamp;
use crate::newgrf_vehicle::Services;
use crate::services_assert::not_reached;
use crate::sprites::PALETTE_CRASH;
use crate::vehicle_base::VehicleSpriteSeq;
use crate::vehicle_type::{EngineImageType, VehicleType};
use crate::zoom_func::un_scale_gui;

/// The arguments of `DrawVehicleEngine`, and of the original's function for each vehicle type.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnginePicture {
    /// Minimum horizontal position to use for drawing the engine
    pub(crate) left: i32,
    /// Maximum horizontal position to use for drawing the engine
    pub(crate) right: i32,
    /// Horizontal position to use for drawing the engine.
    pub(crate) preferred_x: i32,
    /// Vertical position to use for drawing the engine.
    pub(crate) y: i32,
    /// Engine to draw.
    pub(crate) engine: EngineID,
    /// Palette to use for drawing.
    pub(crate) pal: PaletteID,
    /// Context the sprite is used in.
    pub(crate) image_type: EngineImageType,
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
pub(crate) struct EngineSpriteSize {
    /// The width of the sprite.
    pub(crate) width: u32,
    /// The height of the sprite.
    pub(crate) height: u32,
    /// Number of pixels to shift the sprite to the right.
    pub(crate) xoffs: i32,
    /// Number of pixels to shift the sprite downwards.
    pub(crate) yoffs: i32,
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

/// The table of the vehicles' sprites.
fn sprites() -> &'static Services {
    crate::services_assert::shared().vehicles().newgrf()
}

/// `DrawVehicleEngine`: draw an engine.
pub(crate) fn draw_vehicle_engine(picture: &EnginePicture) {
    let s = sprites();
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
/// `image_type` is the context the sprite is used in.
pub(crate) fn get_engine_sprite_size(
    engine: EngineID,
    image_type: EngineImageType,
) -> EngineSpriteSize {
    let s = sprites();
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
