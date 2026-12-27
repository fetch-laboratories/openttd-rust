/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The colour maps of vehicles and engines (`vehicle.cpp`): `GetEngineColourMap`,
//! `GetVehiclePalette` and `GetEnginePalette`. They find their tables themselves, for the
//! windows. A vehicle caches its map in `colourmap`.

use crate::bitmath_func::{gb, has_bit};
use crate::company_type::CompanyID;
use crate::engine_type::{EngineID, EngineMiscFlag};
use crate::gfx_type::PaletteID;
use crate::livery::Livery;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, VehicleCallbackMask};
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_vehicle::get_vehicle_callback;
use crate::raw_field::read_field;
use crate::settings_type::settings_client;
use crate::sprites::{PAL_NONE, PALETTE_RECOLOUR_START, SPR_2CCMAP_BASE};
use crate::vehicle::{VehicleRef, maintenance};

/// The colours of a live livery.
#[expect(unsafe_code, reason = "field-sized loads of a live livery")]
fn colours(livery: *mut Livery) -> (PaletteID, PaletteID) {
    (
        read_field!(livery, colour1).to_underlying().into(),
        read_field!(livery, colour2).to_underlying().into(),
    )
}

/// `GetEngineColourMap`. `parent_engine_type` is the engine of the front vehicle, and `v` the
/// vehicle, or `None` for an engine in a window.
fn get_engine_colour_map(
    engine_type: EngineID,
    company: CompanyID,
    parent_engine_type: EngineID,
    v: Option<VehicleRef>,
) -> PaletteID {
    let mut map = v.map_or(PAL_NONE, VehicleRef::colourmap);

    /* Return cached value if any */
    if map != PAL_NONE {
        return map;
    }

    let vs = crate::services_assert::shared().vehicles();
    let e = crate::engine_capabilities::get(vs, engine_type);

    /* Check if we should use the colour map callback */
    if e.info()
        .callback_mask()
        .test(VehicleCallbackMask::ColourRemap)
    {
        let callback = get_vehicle_callback(
            vs.newgrf(),
            CallbackID::CBID_VEHICLE_COLOUR_MAPPING,
            0,
            0,
            engine_type,
            v,
            RegisterSpan::EMPTY,
        );
        /* Failure means "use the default two-colour" */
        if callback != CALLBACK_FAILED {
            // Returning 0x4000 (resp. 0xC000) coincidences with default value (PAL_NONE)
            const { assert!(PAL_NONE == 0) };
            map = gb(callback.into(), 0, 14);
            /* If bit 14 is set, then the company colours are applied to the
             * map else it's returned as-is. */
            if !has_bit(callback, 14) {
                /* Update cache */
                if let Some(v) = v {
                    v.set_colourmap(map);
                }
                return map;
            }
        }
    }

    let twocc = e.info().misc_flags().test(EngineMiscFlag::Uses2CC);

    if map == PAL_NONE {
        map = if twocc {
            SPR_2CCMAP_BASE
        } else {
            PALETTE_RECOLOUR_START
        };
    }

    let identity = maintenance::Services::of(vs).company();
    /* Spectator has news shown too, but has invalid company ID - as well as dedicated server */
    if !crate::company_base::is_valid_id(identity, company) {
        return map;
    }

    let (colour1, colour2) = colours(crate::company_identity::get_engine_livery(
        identity,
        engine_type,
        company,
        parent_engine_type,
        v,
        settings_client().gui.liveries.get(),
    ));

    map += colour1;
    if twocc {
        map += colour2 * 16;
    }

    /* Update cache */
    if let Some(v) = v {
        v.set_colourmap(map);
    }
    map
}

/// `GetEnginePalette`: get the colour map for an engine. This used for unbuilt engines in the user
/// interface. Returns a ready-to-use palette modifier.
pub(crate) fn get_engine_palette(engine_type: EngineID, company: CompanyID) -> PaletteID {
    get_engine_colour_map(engine_type, company, EngineID::Invalid, None)
}

/// `GetVehiclePalette`: get the colour map for a vehicle. Returns a ready-to-use palette modifier.
pub(crate) fn get_vehicle_palette(v: VehicleRef) -> PaletteID {
    let first_engine = if v.is_ground_vehicle() {
        v.get_ground_vehicle_cache().first_engine()
    } else {
        EngineID::Invalid
    };
    get_engine_colour_map(v.engine_type(), v.owner(), first_engine, Some(v))
}

/// `GetEnginePalette`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_engine_palette(engine_type: u16, company: u8) -> PaletteID {
    get_engine_palette(
        EngineID::from_base(engine_type),
        CompanyID::from_base(company),
    )
}

/// `GetVehiclePalette`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_vehicle_palette(v: VehicleRef) -> PaletteID {
    get_vehicle_palette(v)
}

#[cfg(test)]
mod tests;
