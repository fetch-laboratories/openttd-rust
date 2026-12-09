/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handlers for vehicles: `newgrf_act0_trains.cpp`'s
//! `RailVehicleChangeInfo`, `newgrf_act0_roadvehs.cpp`'s `RoadVehicleChangeInfo`,
//! `newgrf_act0_ships.cpp`'s `ShipVehicleChangeInfo` and `newgrf_act0_aircraft.cpp`'s
//! `AircraftVehicleChangeInfo`.
//!
//! The handlers run in the loader's serialized steps, under [`super`]'s contract: each engine
//! [`get_new_engine`] returns is a live engine of the pool, `_gted` holds an element for it,
//! and a pointer from [`gted`] is used only at its statement, as no handler resizes or clears
//! `_gted`. A `GRFFile::railtype_list` span is read where the original reads the member and
//! indexed only below its size, before any call that can change it. The settings catalog's
//! `has_2cc` names the process-lifetime `_loaded_newgrf_features.has_2CC`.
//!
//! A read that fails returns [`OTTDByteReaderSignal`] through the handler at the point the
//! original's read throws, leaving what the case stored before it; the export returns -1 and
//! its C++ handler rethrows the reader's error.
use super::{
    Services, alter_vehicle_list_order, common_vehicle_change_info, convert_ttd_base_price,
    get_new_engine, gted, is_valid_newgrf_image_index, translate_refit_mask,
};
use crate::bitmath_func::{assign_bit8, has_bit, sb_u8, sb_u16};
use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes, is_valid_cargo_type};
use crate::cargotype::CargoClasses;
use crate::debug::grf_msg;
use crate::engine_capabilities;
use crate::engine_type::{
    AIR_HELI, EngineClass, EngineID, EngineMiscFlag, EngineMiscFlags, ExtraEngineFlags,
    RailVehicleTypes, VE_DEFAULT, VE_DISABLE_EFFECT, VE_TYPE_COUNT, VE_TYPE_START,
};
use crate::newgrf::{CargoLabelChoice, GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_bytereader::{
    ByteReaderRef, NativeByteReader, OTTDByteReaderSignal, Read, Services as ReaderServices,
};
use crate::newgrf_callbacks::VehicleCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_properties::PropertyID;
use crate::rail_type::RailTypeLabel;
use crate::services_assert::assert_with;
use crate::sound_type::SoundID;
use crate::timer_game_calendar::CalendarDate;
use crate::vehicle::VehicleType;
use crate::vehicle_func::CustomVehicleSpriteNum;

/// `RailVehicleChangeInfo`: define properties for rail vehicles. `grffile` is
/// `_cur_gps.grffile`, `first` the local ID of the first vehicle, `last` the local ID of the
/// last vehicle, `prop` the property to change and `buf` the property value.
#[allow(
    unsafe_code,
    reason = "elements of `_gted`, the file's rail type list and `has_2CC` under the module's contract"
)]
#[allow(
    clippy::too_many_lines,
    reason = "`RailVehicleChangeInfo` is one original body, its switch read case by case beside the original"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`GetNewEngine`'s `uint16_t internal_id` of the `uint id`, `retire_early`'s `int8_t` of the byte, `TimerGameCalendar::Date` of the dword, `curve_speed_mod`'s `int16_t` of the word and `static_cast<ExtraEngineFlags>` of the dword to the set's `uint8_t`"
)]
pub(crate) fn rail_vehicle_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    for id in first..last {
        let Some(e) = get_new_engine(s, grffile, VehicleType::VEH_TRAIN, id as u16, false) else {
            return Ok(ChangeInfoResult::CIR_INVALID_ID); // No engine could be allocated, so neither can any next vehicles
        };

        let ei = e.info();
        let rvi = e.rail_veh_info();

        match prop {
            // Track type
            0x05 => {
                let tracktype = buf.read_byte()?;

                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).railtypelabels.clear() };
                let railtype_list = grffile.railtype_list();
                if usize::from(tracktype) < railtype_list.len() {
                    // SAFETY: Below the list's size, read with no call between.
                    let label = unsafe { railtype_list.at(usize::from(tracktype)) };
                    // SAFETY: The module's contract.
                    unsafe { (*gted(index)).railtypelabels.push(label) };
                    continue;
                }

                match tracktype {
                    0 => {
                        let label = if rvi.engclass().0 >= 2 {
                            RailTypeLabel::RAILTYPE_LABEL_ELECTRIC
                        } else {
                            RailTypeLabel::RAILTYPE_LABEL_RAIL
                        };
                        // SAFETY: The module's contract.
                        unsafe { (*gted(index)).railtypelabels.push(label) };
                    }
                    1 => {
                        // SAFETY: The module's contract.
                        unsafe {
                            (*gted(index))
                                .railtypelabels
                                .push(RailTypeLabel::RAILTYPE_LABEL_MONO);
                        }
                    }
                    2 => {
                        // SAFETY: The module's contract.
                        unsafe {
                            (*gted(index))
                                .railtypelabels
                                .push(RailTypeLabel::RAILTYPE_LABEL_MAGLEV);
                        }
                    }
                    _ => grf_msg!(
                        1,
                        "RailVehicleChangeInfo: Invalid track type {} specified, ignoring",
                        tracktype
                    ),
                }
            }

            // AI passenger service
            0x08 => {
                // Tells the AI that this engine is designed for passenger services and
                // shouldn't be used for freight.
                rvi.set_ai_passenger_only(buf.read_byte()?);
            }

            // 0x09 Speed (1 unit is 1 km-ish/h)
            p if p == i32::from(PropertyID::PROP_TRAIN_SPEED.0) => {
                let mut speed = buf.read_word()?;
                if speed == 0xFFFF {
                    speed = 0;
                }

                rvi.set_max_speed(speed);
            }

            // 0x0B Power
            p if p == i32::from(PropertyID::PROP_TRAIN_POWER.0) => {
                rvi.set_power(buf.read_word()?);

                // Set engine / wagon state based on power
                if rvi.power() != 0 {
                    if rvi.railveh_type() == RailVehicleTypes::RAILVEH_WAGON {
                        rvi.set_railveh_type(RailVehicleTypes::RAILVEH_SINGLEHEAD);
                    }
                } else {
                    rvi.set_railveh_type(RailVehicleTypes::RAILVEH_WAGON);
                }
            }

            // 0x0D Running cost factor
            p if p == i32::from(PropertyID::PROP_TRAIN_RUNNING_COST_FACTOR.0) => {
                rvi.set_running_cost(buf.read_byte()?);
            }

            // Running cost base
            0x0E => convert_ttd_base_price(buf.read_dword()?, "RailVehicleChangeInfo", |price| {
                rvi.set_running_cost_class(price);
            }),

            // Sprite ID
            0x12 => {
                let mut spriteid = buf.read_byte()?;
                let orig_spriteid = spriteid;

                // TTD sprite IDs point to a location in a 16bit array, but we use it as an
                // array index, so we need it to be half the original value.
                if u32::from(spriteid) < CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 {
                    spriteid >>= 1;
                }

                if is_valid_newgrf_image_index(spriteid, s.is_valid_image_index_train) {
                    rvi.set_image_index(spriteid);
                } else {
                    grf_msg!(
                        1,
                        "RailVehicleChangeInfo: Invalid Sprite {} specified, ignoring",
                        orig_spriteid
                    );
                    rvi.set_image_index(0);
                }
            }

            // Dual-headed
            0x13 => {
                let dual = buf.read_byte()?;

                if dual != 0 {
                    rvi.set_railveh_type(RailVehicleTypes::RAILVEH_MULTIHEAD);
                } else {
                    rvi.set_railveh_type(if rvi.power() == 0 {
                        RailVehicleTypes::RAILVEH_WAGON
                    } else {
                        RailVehicleTypes::RAILVEH_SINGLEHEAD
                    });
                }
            }

            // 0x14 Cargo capacity
            p if p == i32::from(PropertyID::PROP_TRAIN_CARGO_CAPACITY.0) => {
                rvi.set_capacity(buf.read_byte()?);
            }

            // Cargo type
            0x15 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
                let ctype = buf.read_byte()?;

                if ctype == 0xFF {
                    // 0xFF is specified as 'use first refittable'
                    ei.set_cargo_type(CargoType::INVALID_CARGO);
                } else {
                    // Use translated cargo. Might result in INVALID_CARGO (first refittable),
                    // if cargo is not defined.
                    ei.set_cargo_type(get_cargo_translation(ctype, grffile, false));
                    if ei.cargo_type() == CargoType::INVALID_CARGO {
                        grf_msg!(
                            2,
                            "RailVehicleChangeInfo: Invalid cargo type {}, using first refittable",
                            ctype
                        );
                    }
                }
                ei.set_cargo_label(CargoLabelChoice {
                    value: CargoLabel::CT_INVALID.0,
                    mixed: false,
                });
            }

            // 0x16 Weight
            p if p == i32::from(PropertyID::PROP_TRAIN_WEIGHT.0) => {
                let byte = buf.read_byte()?;
                let mut weight = rvi.weight();
                sb_u16(&mut weight, 0, 8, u16::from(byte));
                rvi.set_weight(weight);
            }

            // 0x17 Cost factor
            p if p == i32::from(PropertyID::PROP_TRAIN_COST_FACTOR.0) => {
                rvi.set_cost_factor(buf.read_byte()?);
            }

            // AI rank
            0x18 => {
                grf_msg!(
                    2,
                    "RailVehicleChangeInfo: Property 0x18 'AI rank' not used by NoAI, ignored."
                );
                buf.read_byte()?;
            }

            // Engine traction type
            0x19 => {
                // What do the individual numbers mean?
                // 0x00 .. 0x07: Steam
                // 0x08 .. 0x27: Diesel
                // 0x28 .. 0x31: Electric
                // 0x32 .. 0x37: Monorail
                // 0x38 .. 0x41: Maglev
                let traction = buf.read_byte()?;
                let engclass = if traction <= 0x07 {
                    EngineClass::EC_STEAM
                } else if traction <= 0x27 {
                    EngineClass::EC_DIESEL
                } else if traction <= 0x31 {
                    EngineClass::EC_ELECTRIC
                } else if traction <= 0x37 {
                    EngineClass::EC_MONORAIL
                } else if traction <= 0x41 {
                    EngineClass::EC_MAGLEV
                } else {
                    continue;
                };

                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                if grffile.railtype_list().is_empty()
                    && !unsafe { (*gted(index)).railtypelabels.is_empty() }
                {
                    // Use traction type to select between normal and electrified rail only
                    // when no translation list is in place.
                    // SAFETY: The module's contract; the list is not empty.
                    unsafe {
                        if (&(*gted(index)).railtypelabels)[0] == RailTypeLabel::RAILTYPE_LABEL_RAIL
                            && engclass >= EngineClass::EC_ELECTRIC
                        {
                            (&mut (*gted(index)).railtypelabels)[0] =
                                RailTypeLabel::RAILTYPE_LABEL_ELECTRIC;
                        }
                        if (&(*gted(index)).railtypelabels)[0]
                            == RailTypeLabel::RAILTYPE_LABEL_ELECTRIC
                            && engclass < EngineClass::EC_ELECTRIC
                        {
                            (&mut (*gted(index)).railtypelabels)[0] =
                                RailTypeLabel::RAILTYPE_LABEL_RAIL;
                        }
                    }
                }

                rvi.set_engclass(engclass);
            }

            // Alter purchase list sort order
            0x1A => alter_vehicle_list_order(
                engine_capabilities::index(s.capabilities, e),
                buf.read_extended_byte()?,
            ),

            // Powered wagons power bonus
            0x1B => rvi.set_pow_wag_power(buf.read_word()?),

            // Refit cost
            0x1C => ei.set_refit_cost(buf.read_byte()?),

            // Refit cargo
            0x1D => {
                let mask = buf.read_dword()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).update_refittability(mask != 0) };
                ei.set_refit_mask(translate_refit_mask(mask, grffile));
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
            }

            // Callback
            0x1E => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 0, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // 0x1F Tractive effort coefficient
            p if p == i32::from(PropertyID::PROP_TRAIN_TRACTIVE_EFFORT.0) => {
                rvi.set_tractive_effort(buf.read_byte()?);
            }

            // Air drag
            0x20 => rvi.set_air_drag(buf.read_byte()?),

            // 0x21 Shorter vehicle
            p if p == i32::from(PropertyID::PROP_TRAIN_SHORTEN_FACTOR.0) => {
                rvi.set_shorten_factor(buf.read_byte()?);
            }

            // Visual effect
            0x22 => {
                rvi.set_visual_effect(buf.read_byte()?);
                // Avoid accidentally setting visual_effect to the default value
                // Since bit 6 (disable effects) is set anyways, we can safely erase some bits.
                if rvi.visual_effect() == VE_DEFAULT {
                    assert_with(|| has_bit(rvi.visual_effect(), VE_DISABLE_EFFECT));
                    let mut visual_effect = rvi.visual_effect();
                    sb_u8(&mut visual_effect, VE_TYPE_START, VE_TYPE_COUNT, 0);
                    rvi.set_visual_effect(visual_effect);
                }
            }

            // Powered wagons weight bonus
            0x23 => rvi.set_pow_wag_weight(buf.read_byte()?),

            // High byte of vehicle weight
            0x24 => {
                let weight = buf.read_byte()?;

                if weight > 4 {
                    grf_msg!(
                        2,
                        "RailVehicleChangeInfo: Nonsensical weight of {} tons, ignoring",
                        u32::from(weight) << 8
                    );
                } else {
                    let mut rvi_weight = rvi.weight();
                    sb_u16(&mut rvi_weight, 8, 8, u16::from(weight));
                    rvi.set_weight(rvi_weight);
                }
            }

            // 0x25 User-defined bit mask to set when checking veh. var. 42
            p if p == i32::from(PropertyID::PROP_TRAIN_USER_DATA.0) => {
                rvi.set_user_def_data(buf.read_byte()?);
            }

            // Retire vehicle early
            0x26 => ei.set_retire_early(buf.read_byte()? as i8),

            // Miscellaneous flags
            0x27 => {
                ei.set_misc_flags(EngineMiscFlags(buf.read_byte()?));
                let has_2cc = s.shared().settings().has_2cc;
                // SAFETY: The module's contract.
                unsafe {
                    has_2cc.write(has_2cc.read() | ei.misc_flags().test(EngineMiscFlag::Uses2CC));
                }
            }

            // Cargo classes allowed
            0x28 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_allowed = CargoClasses(buf.read_word()?);
                    let any = !(*gted(index)).cargo_allowed.none();
                    (*gted(index)).update_refittability(any);
                    (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                }
            }

            // Cargo classes disallowed
            0x29 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_disallowed = CargoClasses(buf.read_word()?);
                    (*gted(index)).update_refittability(false);
                }
            }

            // Long format introduction date (days since year 0)
            0x2A => ei.set_base_intro(CalendarDate(buf.read_dword()? as i32)),

            // 0x2B Cargo aging period
            p if p == i32::from(PropertyID::PROP_TRAIN_CARGO_AGE_PERIOD.0) => {
                ei.set_cargo_age_period(buf.read_word()?);
            }

            // CTT refit include list
            // CTT refit exclude list
            0x2C | 0x2D => {
                let count = buf.read_byte()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; `ctt` is used before any resize of `_gted`,
                // as the original's reference is.
                unsafe {
                    (*gted(index)).update_refittability(prop == 0x2C && count != 0);
                    if prop == 0x2C {
                        (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                    }
                    let ctt: *mut CargoTypes = if prop == 0x2C {
                        &raw mut (*gted(index)).ctt_include_mask
                    } else {
                        &raw mut (*gted(index)).ctt_exclude_mask
                    };
                    *ctt = CargoTypes(0);
                    for _ in 0..count {
                        let ctype = get_cargo_translation(buf.read_byte()?, grffile, false);
                        if is_valid_cargo_type(ctype.0) {
                            (*ctt).set_bit(ctype);
                        }
                    }
                }
            }

            // 0x2E Curve speed modifier
            p if p == i32::from(PropertyID::PROP_TRAIN_CURVE_SPEED_MOD.0) => {
                rvi.set_curve_speed_mod(buf.read_word()? as i16);
            }

            // Engine variant
            0x2F => ei.set_variant_id(EngineID(buf.read_word()?)),

            // Extra miscellaneous flags
            0x30 => ei.set_extra_flags(ExtraEngineFlags(buf.read_dword()? as u8)),

            // Callback additional mask
            0x31 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 8, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Cargo classes required for a refit.
            0x32 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).cargo_allowed_required = CargoClasses(buf.read_word()?) };
            }

            // Badge list
            0x33 => e.set_badges(buf.read_badge_list(GrfSpecFeature::GSF_TRAINS)?),

            // List of track types
            0x34 => {
                let count = buf.read_byte()?;

                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).railtypelabels.clear() };
                for _ in 0..count {
                    let tracktype = buf.read_byte()?;

                    let railtype_list = grffile.railtype_list();
                    if usize::from(tracktype) < railtype_list.len() {
                        // SAFETY: Below the list's size, read with no call between; then the
                        // module's contract.
                        unsafe {
                            let label = railtype_list.at(usize::from(tracktype));
                            (*gted(index)).railtypelabels.push(label);
                        }
                    } else {
                        grf_msg!(
                            1,
                            "RailVehicleChangeInfo: Invalid track type {} specified, ignoring",
                            tracktype
                        );
                    }
                }
            }

            _ => ret = common_vehicle_change_info(ei, prop, buf)?,
        }
    }

    Ok(ret)
}

/// `RoadVehicleChangeInfo`: define properties for road vehicles. `grffile` is
/// `_cur_gps.grffile`, `first` the local ID of the first vehicle, `last` the local ID of the
/// last vehicle, `prop` the property to change and `buf` the property value.
#[allow(
    unsafe_code,
    reason = "elements of `_gted` and `has_2CC` under the module's contract"
)]
#[allow(
    clippy::too_many_lines,
    reason = "`RoadVehicleChangeInfo` is one original body, its switch read case by case beside the original"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`GetNewEngine`'s `uint16_t internal_id` of the `uint id`, `CUSTOM_VEHICLE_SPRITENUM` stored in the `uint8_t spriteid`, `retire_early`'s `int8_t` of the byte, `TimerGameCalendar::Date` of the dword and `static_cast<ExtraEngineFlags>` of the dword to the set's `uint8_t`"
)]
pub(crate) fn road_vehicle_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    for id in first..last {
        let Some(e) = get_new_engine(s, grffile, VehicleType::VEH_ROAD, id as u16, false) else {
            return Ok(ChangeInfoResult::CIR_INVALID_ID); // No engine could be allocated, so neither can any next vehicles
        };

        let ei = e.info();
        let rvi = e.road_veh_info();

        match prop {
            // Road/tram type
            0x05 => {
                // RoadTypeLabel is looked up later after the engine's road/tram flag is set,
                // however 0 means the value has not been set.
                let roadtramtype = buf.read_byte()?.wrapping_add(1);
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).roadtramtype = roadtramtype };
            }

            // Speed (1 unit is 0.5 kmh)
            0x08 => rvi.set_max_speed(u16::from(buf.read_byte()?)),

            // 0x09 Running cost factor
            p if p == i32::from(PropertyID::PROP_ROADVEH_RUNNING_COST_FACTOR.0) => {
                rvi.set_running_cost(buf.read_byte()?);
            }

            // Running cost base
            0x0A => convert_ttd_base_price(buf.read_dword()?, "RoadVehicleChangeInfo", |price| {
                rvi.set_running_cost_class(price);
            }),

            // Sprite ID
            0x0E => {
                let mut spriteid = buf.read_byte()?;
                let orig_spriteid = spriteid;

                // cars have different custom id in the GRF file
                if spriteid == 0xFF {
                    spriteid = CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 as u8;
                }

                if u32::from(spriteid) < CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 {
                    spriteid >>= 1;
                }

                if is_valid_newgrf_image_index(spriteid, s.is_valid_image_index_road) {
                    rvi.set_image_index(spriteid);
                } else {
                    grf_msg!(
                        1,
                        "RoadVehicleChangeInfo: Invalid Sprite {} specified, ignoring",
                        orig_spriteid
                    );
                    rvi.set_image_index(0);
                }
            }

            // 0x0F Cargo capacity
            p if p == i32::from(PropertyID::PROP_ROADVEH_CARGO_CAPACITY.0) => {
                rvi.set_capacity(buf.read_byte()?);
            }

            // Cargo type
            0x10 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
                let ctype = buf.read_byte()?;

                if ctype == 0xFF {
                    // 0xFF is specified as 'use first refittable'
                    ei.set_cargo_type(CargoType::INVALID_CARGO);
                } else {
                    // Use translated cargo. Might result in INVALID_CARGO (first refittable),
                    // if cargo is not defined.
                    ei.set_cargo_type(get_cargo_translation(ctype, grffile, false));
                    if ei.cargo_type() == CargoType::INVALID_CARGO {
                        grf_msg!(
                            2,
                            "RoadVehicleChangeInfo: Invalid cargo type {}, using first refittable",
                            ctype
                        );
                    }
                }
                ei.set_cargo_label(CargoLabelChoice {
                    value: CargoLabel::CT_INVALID.0,
                    mixed: false,
                });
            }

            // 0x11 Cost factor
            p if p == i32::from(PropertyID::PROP_ROADVEH_COST_FACTOR.0) => {
                rvi.set_cost_factor(buf.read_byte()?);
            }

            // SFX
            0x12 => {
                rvi.set_sfx(s.get_new_grf_sound_id(grffile, SoundID(u16::from(buf.read_byte()?))));
            }

            // Power in units of 10 HP.
            p if p == i32::from(PropertyID::PROP_ROADVEH_POWER.0) => {
                rvi.set_power(buf.read_byte()?);
            }

            // Weight in units of 1/4 tons.
            p if p == i32::from(PropertyID::PROP_ROADVEH_WEIGHT.0) => {
                rvi.set_weight(buf.read_byte()?);
            }

            // Speed in mph/0.8
            p if p == i32::from(PropertyID::PROP_ROADVEH_SPEED.0) => {
                let rv_max_speed = buf.read_byte()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).rv_max_speed = rv_max_speed };
            }

            // Cargoes available for refitting
            0x16 => {
                let mask = buf.read_dword()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).update_refittability(mask != 0) };
                ei.set_refit_mask(translate_refit_mask(mask, grffile));
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
            }

            // Callback mask
            0x17 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 0, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Tractive effort coefficient in 1/256.
            p if p == i32::from(PropertyID::PROP_ROADVEH_TRACTIVE_EFFORT.0) => {
                rvi.set_tractive_effort(buf.read_byte()?);
            }

            // Air drag
            0x19 => rvi.set_air_drag(buf.read_byte()?),

            // Refit cost
            0x1A => ei.set_refit_cost(buf.read_byte()?),

            // Retire vehicle early
            0x1B => ei.set_retire_early(buf.read_byte()? as i8),

            // Miscellaneous flags
            0x1C => {
                ei.set_misc_flags(EngineMiscFlags(buf.read_byte()?));
                let has_2cc = s.shared().settings().has_2cc;
                // SAFETY: The module's contract.
                unsafe {
                    has_2cc.write(has_2cc.read() | ei.misc_flags().test(EngineMiscFlag::Uses2CC));
                }
            }

            // Cargo classes allowed
            0x1D => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_allowed = CargoClasses(buf.read_word()?);
                    let any = !(*gted(index)).cargo_allowed.none();
                    (*gted(index)).update_refittability(any);
                    (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                }
            }

            // Cargo classes disallowed
            0x1E => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_disallowed = CargoClasses(buf.read_word()?);
                    (*gted(index)).update_refittability(false);
                }
            }

            // Long format introduction date (days since year 0)
            0x1F => ei.set_base_intro(CalendarDate(buf.read_dword()? as i32)),

            // Alter purchase list sort order
            0x20 => alter_vehicle_list_order(
                engine_capabilities::index(s.capabilities, e),
                buf.read_extended_byte()?,
            ),

            // Visual effect
            0x21 => {
                rvi.set_visual_effect(buf.read_byte()?);
                // Avoid accidentally setting visual_effect to the default value
                // Since bit 6 (disable effects) is set anyways, we can safely erase some bits.
                if rvi.visual_effect() == VE_DEFAULT {
                    assert_with(|| has_bit(rvi.visual_effect(), VE_DISABLE_EFFECT));
                    let mut visual_effect = rvi.visual_effect();
                    sb_u8(&mut visual_effect, VE_TYPE_START, VE_TYPE_COUNT, 0);
                    rvi.set_visual_effect(visual_effect);
                }
            }

            // 0x22 Cargo aging period
            p if p == i32::from(PropertyID::PROP_ROADVEH_CARGO_AGE_PERIOD.0) => {
                ei.set_cargo_age_period(buf.read_word()?);
            }

            // 0x23 Shorter vehicle
            p if p == i32::from(PropertyID::PROP_ROADVEH_SHORTEN_FACTOR.0) => {
                rvi.set_shorten_factor(buf.read_byte()?);
            }

            // CTT refit include list
            // CTT refit exclude list
            0x24 | 0x25 => {
                let count = buf.read_byte()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; `ctt` is used before any resize of `_gted`,
                // as the original's reference is.
                unsafe {
                    (*gted(index)).update_refittability(prop == 0x24 && count != 0);
                    if prop == 0x24 {
                        (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                    }
                    let ctt: *mut CargoTypes = if prop == 0x24 {
                        &raw mut (*gted(index)).ctt_include_mask
                    } else {
                        &raw mut (*gted(index)).ctt_exclude_mask
                    };
                    *ctt = CargoTypes(0);
                    for _ in 0..count {
                        let ctype = get_cargo_translation(buf.read_byte()?, grffile, false);
                        if is_valid_cargo_type(ctype.0) {
                            (*ctt).set_bit(ctype);
                        }
                    }
                }
            }

            // Engine variant
            0x26 => ei.set_variant_id(EngineID(buf.read_word()?)),

            // Extra miscellaneous flags
            0x27 => ei.set_extra_flags(ExtraEngineFlags(buf.read_dword()? as u8)),

            // Callback additional mask
            0x28 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 8, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Cargo classes required for a refit.
            0x29 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).cargo_allowed_required = CargoClasses(buf.read_word()?) };
            }

            // Badge list
            0x2A => e.set_badges(buf.read_badge_list(GrfSpecFeature::GSF_ROADVEHICLES)?),

            _ => ret = common_vehicle_change_info(ei, prop, buf)?,
        }
    }

    Ok(ret)
}

/// `ShipVehicleChangeInfo`: define properties for ships. `grffile` is `_cur_gps.grffile`,
/// `first` the local ID of the first vehicle, `last` the local ID of the last vehicle, `prop`
/// the property to change and `buf` the property value.
#[allow(
    unsafe_code,
    reason = "elements of `_gted` and `has_2CC` under the module's contract"
)]
#[allow(
    clippy::too_many_lines,
    reason = "`ShipVehicleChangeInfo` is one original body, its switch read case by case beside the original"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`GetNewEngine`'s `uint16_t internal_id` of the `uint id`, `CUSTOM_VEHICLE_SPRITENUM` stored in the `uint8_t spriteid`, `retire_early`'s `int8_t` of the byte, `TimerGameCalendar::Date` of the dword and `static_cast<ExtraEngineFlags>` of the dword to the set's `uint8_t`"
)]
pub(crate) fn ship_vehicle_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    for id in first..last {
        let Some(e) = get_new_engine(s, grffile, VehicleType::VEH_SHIP, id as u16, false) else {
            return Ok(ChangeInfoResult::CIR_INVALID_ID); // No engine could be allocated, so neither can any next vehicles
        };

        let ei = e.info();
        let svi = e.ship_veh_info();

        match prop {
            // Sprite ID
            0x08 => {
                let mut spriteid = buf.read_byte()?;
                let orig_spriteid = spriteid;

                // ships have different custom id in the GRF file
                if spriteid == 0xFF {
                    spriteid = CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 as u8;
                }

                if u32::from(spriteid) < CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 {
                    spriteid >>= 1;
                }

                if is_valid_newgrf_image_index(spriteid, s.is_valid_image_index_ship) {
                    svi.set_image_index(spriteid);
                } else {
                    grf_msg!(
                        1,
                        "ShipVehicleChangeInfo: Invalid Sprite {} specified, ignoring",
                        orig_spriteid
                    );
                    svi.set_image_index(0);
                }
            }

            // Refittable
            0x09 => svi.set_old_refittable(buf.read_byte()? != 0),

            // 0x0A Cost factor
            p if p == i32::from(PropertyID::PROP_SHIP_COST_FACTOR.0) => {
                svi.set_cost_factor(buf.read_byte()?);
            }

            // 0x0B Speed (1 unit is 0.5 km-ish/h). Use 0x23 to achieve higher speeds.
            p if p == i32::from(PropertyID::PROP_SHIP_SPEED.0) => {
                svi.set_max_speed(u16::from(buf.read_byte()?));
            }

            // Cargo type
            0x0C => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
                let ctype = buf.read_byte()?;

                if ctype == 0xFF {
                    // 0xFF is specified as 'use first refittable'
                    ei.set_cargo_type(CargoType::INVALID_CARGO);
                } else {
                    // Use translated cargo. Might result in INVALID_CARGO (first refittable),
                    // if cargo is not defined.
                    ei.set_cargo_type(get_cargo_translation(ctype, grffile, false));
                    if ei.cargo_type() == CargoType::INVALID_CARGO {
                        grf_msg!(
                            2,
                            "ShipVehicleChangeInfo: Invalid cargo type {}, using first refittable",
                            ctype
                        );
                    }
                }
                ei.set_cargo_label(CargoLabelChoice {
                    value: CargoLabel::CT_INVALID.0,
                    mixed: false,
                });
            }

            // 0x0D Cargo capacity
            p if p == i32::from(PropertyID::PROP_SHIP_CARGO_CAPACITY.0) => {
                svi.set_capacity(buf.read_word()?);
            }

            // 0x0F Running cost factor
            p if p == i32::from(PropertyID::PROP_SHIP_RUNNING_COST_FACTOR.0) => {
                svi.set_running_cost(buf.read_byte()?);
            }

            // SFX
            0x10 => {
                svi.set_sfx(s.get_new_grf_sound_id(grffile, SoundID(u16::from(buf.read_byte()?))));
            }

            // Cargoes available for refitting
            0x11 => {
                let mask = buf.read_dword()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).update_refittability(mask != 0) };
                ei.set_refit_mask(translate_refit_mask(mask, grffile));
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
            }

            // Callback mask
            0x12 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 0, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Refit cost
            0x13 => ei.set_refit_cost(buf.read_byte()?),

            // Ocean speed fraction
            0x14 => svi.set_ocean_speed_frac(buf.read_byte()?),

            // Canal speed fraction
            0x15 => svi.set_canal_speed_frac(buf.read_byte()?),

            // Retire vehicle early
            0x16 => ei.set_retire_early(buf.read_byte()? as i8),

            // Miscellaneous flags
            0x17 => {
                ei.set_misc_flags(EngineMiscFlags(buf.read_byte()?));
                let has_2cc = s.shared().settings().has_2cc;
                // SAFETY: The module's contract.
                unsafe {
                    has_2cc.write(has_2cc.read() | ei.misc_flags().test(EngineMiscFlag::Uses2CC));
                }
            }

            // Cargo classes allowed
            0x18 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_allowed = CargoClasses(buf.read_word()?);
                    let any = !(*gted(index)).cargo_allowed.none();
                    (*gted(index)).update_refittability(any);
                    (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                }
            }

            // Cargo classes disallowed
            0x19 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_disallowed = CargoClasses(buf.read_word()?);
                    (*gted(index)).update_refittability(false);
                }
            }

            // Long format introduction date (days since year 0)
            0x1A => ei.set_base_intro(CalendarDate(buf.read_dword()? as i32)),

            // Alter purchase list sort order
            0x1B => alter_vehicle_list_order(
                engine_capabilities::index(s.capabilities, e),
                buf.read_extended_byte()?,
            ),

            // Visual effect
            0x1C => {
                svi.set_visual_effect(buf.read_byte()?);
                // Avoid accidentally setting visual_effect to the default value
                // Since bit 6 (disable effects) is set anyways, we can safely erase some bits.
                if svi.visual_effect() == VE_DEFAULT {
                    assert_with(|| has_bit(svi.visual_effect(), VE_DISABLE_EFFECT));
                    let mut visual_effect = svi.visual_effect();
                    sb_u8(&mut visual_effect, VE_TYPE_START, VE_TYPE_COUNT, 0);
                    svi.set_visual_effect(visual_effect);
                }
            }

            // 0x1D Cargo aging period
            p if p == i32::from(PropertyID::PROP_SHIP_CARGO_AGE_PERIOD.0) => {
                ei.set_cargo_age_period(buf.read_word()?);
            }

            // CTT refit include list
            // CTT refit exclude list
            0x1E | 0x1F => {
                let count = buf.read_byte()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; `ctt` is used before any resize of `_gted`,
                // as the original's reference is.
                unsafe {
                    (*gted(index)).update_refittability(prop == 0x1E && count != 0);
                    if prop == 0x1E {
                        (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                    }
                    let ctt: *mut CargoTypes = if prop == 0x1E {
                        &raw mut (*gted(index)).ctt_include_mask
                    } else {
                        &raw mut (*gted(index)).ctt_exclude_mask
                    };
                    *ctt = CargoTypes(0);
                    for _ in 0..count {
                        let ctype = get_cargo_translation(buf.read_byte()?, grffile, false);
                        if is_valid_cargo_type(ctype.0) {
                            (*ctt).set_bit(ctype);
                        }
                    }
                }
            }

            // Engine variant
            0x20 => ei.set_variant_id(EngineID(buf.read_word()?)),

            // Extra miscellaneous flags
            0x21 => ei.set_extra_flags(ExtraEngineFlags(buf.read_dword()? as u8)),

            // Callback additional mask
            0x22 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 8, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Speed (1 unit is 0.5 km-ish/h)
            0x23 => svi.set_max_speed(buf.read_word()?),

            // Acceleration (1 unit is 0.5 km-ish/h per tick)
            0x24 => svi.set_acceleration(1.max(buf.read_byte()?)),

            // Cargo classes required for a refit.
            0x25 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).cargo_allowed_required = CargoClasses(buf.read_word()?) };
            }

            // Badge list
            0x26 => e.set_badges(buf.read_badge_list(GrfSpecFeature::GSF_SHIPS)?),

            _ => ret = common_vehicle_change_info(ei, prop, buf)?,
        }
    }

    Ok(ret)
}

/// `AircraftVehicleChangeInfo`: define properties for aircraft. `grffile` is
/// `_cur_gps.grffile`, `first` the local ID of the first vehicle, `last` the local ID of the
/// last vehicle, `prop` the property to change and `buf` the property value.
#[allow(
    unsafe_code,
    reason = "elements of `_gted` and `has_2CC` under the module's contract"
)]
#[allow(
    clippy::too_many_lines,
    reason = "`AircraftVehicleChangeInfo` is one original body, its switch read case by case beside the original"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`GetNewEngine`'s `uint16_t internal_id` of the `uint id`, `CUSTOM_VEHICLE_SPRITENUM` stored in the `uint8_t spriteid`, `retire_early`'s `int8_t` of the byte, `TimerGameCalendar::Date` of the dword and `static_cast<ExtraEngineFlags>` of the dword to the set's `uint8_t`"
)]
pub(crate) fn aircraft_vehicle_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    for id in first..last {
        let Some(e) = get_new_engine(s, grffile, VehicleType::VEH_AIRCRAFT, id as u16, false)
        else {
            return Ok(ChangeInfoResult::CIR_INVALID_ID); // No engine could be allocated, so neither can any next vehicles
        };

        let ei = e.info();
        let avi = e.aircraft_veh_info();

        match prop {
            // Sprite ID
            0x08 => {
                let mut spriteid = buf.read_byte()?;
                let orig_spriteid = spriteid;

                // aircraft have different custom id in the GRF file
                if spriteid == 0xFF {
                    spriteid = CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 as u8;
                }

                if u32::from(spriteid) < CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.0 {
                    spriteid >>= 1;
                }

                if is_valid_newgrf_image_index(spriteid, s.is_valid_image_index_aircraft) {
                    avi.set_image_index(spriteid);
                } else {
                    grf_msg!(
                        1,
                        "AircraftVehicleChangeInfo: Invalid Sprite {} specified, ignoring",
                        orig_spriteid
                    );
                    avi.set_image_index(0);
                }
            }

            // Helicopter
            0x09 => {
                if buf.read_byte()? == 0 {
                    avi.set_subtype(AIR_HELI);
                } else {
                    let mut subtype = avi.subtype();
                    sb_u8(&mut subtype, 0, 1, 1); // AIR_CTOL
                    avi.set_subtype(subtype);
                }
            }

            // Large
            0x0A => {
                let large = buf.read_byte()? != 0;
                let mut subtype = avi.subtype();
                assign_bit8(&mut subtype, 1, large); // AIR_FAST
                avi.set_subtype(subtype);
            }

            // 0x0B Cost factor
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_COST_FACTOR.0) => {
                avi.set_cost_factor(buf.read_byte()?);
            }

            // 0x0C Speed (1 unit is 8 mph, we translate to 1 unit is 1 km-ish/h)
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_SPEED.0) => {
                avi.set_max_speed((u16::from(buf.read_byte()?) * 128) / 10);
            }

            // Acceleration
            0x0D => avi.set_acceleration(buf.read_byte()?),

            // 0x0E Running cost factor
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_RUNNING_COST_FACTOR.0) => {
                avi.set_running_cost(buf.read_byte()?);
            }

            // 0x0F Passenger capacity
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_PASSENGER_CAPACITY.0) => {
                avi.set_passenger_capacity(buf.read_word()?);
            }

            // 0x11 Mail capacity
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_MAIL_CAPACITY.0) => {
                avi.set_mail_capacity(buf.read_byte()?);
            }

            // SFX
            0x12 => {
                avi.set_sfx(s.get_new_grf_sound_id(grffile, SoundID(u16::from(buf.read_byte()?))));
            }

            // Cargoes available for refitting
            0x13 => {
                let mask = buf.read_dword()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).update_refittability(mask != 0) };
                ei.set_refit_mask(translate_refit_mask(mask, grffile));
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).defaultcargo_grf = grffile.as_ptr() };
            }

            // Callback mask
            0x14 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 0, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Refit cost
            0x15 => ei.set_refit_cost(buf.read_byte()?),

            // Retire vehicle early
            0x16 => ei.set_retire_early(buf.read_byte()? as i8),

            // Miscellaneous flags
            0x17 => {
                ei.set_misc_flags(EngineMiscFlags(buf.read_byte()?));
                let has_2cc = s.shared().settings().has_2cc;
                // SAFETY: The module's contract.
                unsafe {
                    has_2cc.write(has_2cc.read() | ei.misc_flags().test(EngineMiscFlag::Uses2CC));
                }
            }

            // Cargo classes allowed
            0x18 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_allowed = CargoClasses(buf.read_word()?);
                    let any = !(*gted(index)).cargo_allowed.none();
                    (*gted(index)).update_refittability(any);
                    (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                }
            }

            // Cargo classes disallowed
            0x19 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; each statement ends its access.
                unsafe {
                    (*gted(index)).cargo_disallowed = CargoClasses(buf.read_word()?);
                    (*gted(index)).update_refittability(false);
                }
            }

            // Long format introduction date (days since year 0)
            0x1A => ei.set_base_intro(CalendarDate(buf.read_dword()? as i32)),

            // Alter purchase list sort order
            0x1B => alter_vehicle_list_order(
                engine_capabilities::index(s.capabilities, e),
                buf.read_extended_byte()?,
            ),

            // 0x1C Cargo aging period
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_CARGO_AGE_PERIOD.0) => {
                ei.set_cargo_age_period(buf.read_word()?);
            }

            // CTT refit include list
            // CTT refit exclude list
            0x1D | 0x1E => {
                let count = buf.read_byte()?;
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract; `ctt` is used before any resize of `_gted`,
                // as the original's reference is.
                unsafe {
                    (*gted(index)).update_refittability(prop == 0x1D && count != 0);
                    if prop == 0x1D {
                        (*gted(index)).defaultcargo_grf = grffile.as_ptr();
                    }
                    let ctt: *mut CargoTypes = if prop == 0x1D {
                        &raw mut (*gted(index)).ctt_include_mask
                    } else {
                        &raw mut (*gted(index)).ctt_exclude_mask
                    };
                    *ctt = CargoTypes(0);
                    for _ in 0..count {
                        let ctype = get_cargo_translation(buf.read_byte()?, grffile, false);
                        if is_valid_cargo_type(ctype.0) {
                            (*ctt).set_bit(ctype);
                        }
                    }
                }
            }

            // 0x1F Max aircraft range
            p if p == i32::from(PropertyID::PROP_AIRCRAFT_RANGE.0) => {
                avi.set_max_range(buf.read_word()?);
            }

            // Engine variant
            0x20 => ei.set_variant_id(EngineID(buf.read_word()?)),

            // Extra miscellaneous flags
            0x21 => ei.set_extra_flags(ExtraEngineFlags(buf.read_dword()? as u8)),

            // Callback additional mask
            0x22 => {
                let mut mask = ei.callback_mask().0;
                sb_u16(&mut mask, 8, 8, u16::from(buf.read_byte()?));
                ei.set_callback_mask(VehicleCallbackMasks(mask));
            }

            // Cargo classes required for a refit.
            0x23 => {
                let index = engine_capabilities::index(s.capabilities, e);
                // SAFETY: The module's contract.
                unsafe { (*gted(index)).cargo_allowed_required = CargoClasses(buf.read_word()?) };
            }

            // Badge list
            0x24 => e.set_badges(buf.read_badge_list(GrfSpecFeature::GSF_AIRCRAFT)?),

            _ => ret = common_vehicle_change_info(ei, prop, buf)?,
        }
    }

    Ok(ret)
}

/// A handler's result for its C++ caller: the `ChangeInfoResult`, or -1 where a read failed,
/// which the caller rethrows as the reader's error.
fn change_info_result(result: Result<ChangeInfoResult, OTTDByteReaderSignal>) -> i32 {
    match result {
        Ok(ret) => i32::from(ret.0),
        Err(OTTDByteReaderSignal) => -1,
    }
}

/// [`rail_vehicle_change_info`] for `RailVehicleChangeInfo`'s C++ caller.
///
/// # Safety
/// `file` is the loader's live current file, and `native` a live reader that `reads`
/// accepts, exclusively borrowed for the call.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_rail_vehicle_change_info(
    s: &Services,
    reads: &ReaderServices,
    file: *const GRFFile,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
) -> i32 {
    // SAFETY: The caller's contract.
    let (grffile, mut buf) = unsafe {
        (
            GRFFileRef::of(s.shared(), file),
            ByteReaderRef::new(native, reads),
        )
    };
    change_info_result(rail_vehicle_change_info(
        s, grffile, first, last, prop, &mut buf,
    ))
}

/// [`road_vehicle_change_info`] for `RoadVehicleChangeInfo`'s C++ caller.
///
/// # Safety
/// As [`openttd_rust_rail_vehicle_change_info`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_vehicle_change_info(
    s: &Services,
    reads: &ReaderServices,
    file: *const GRFFile,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
) -> i32 {
    // SAFETY: The caller's contract.
    let (grffile, mut buf) = unsafe {
        (
            GRFFileRef::of(s.shared(), file),
            ByteReaderRef::new(native, reads),
        )
    };
    change_info_result(road_vehicle_change_info(
        s, grffile, first, last, prop, &mut buf,
    ))
}

/// [`ship_vehicle_change_info`] for `ShipVehicleChangeInfo`'s C++ caller.
///
/// # Safety
/// As [`openttd_rust_rail_vehicle_change_info`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_ship_vehicle_change_info(
    s: &Services,
    reads: &ReaderServices,
    file: *const GRFFile,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
) -> i32 {
    // SAFETY: The caller's contract.
    let (grffile, mut buf) = unsafe {
        (
            GRFFileRef::of(s.shared(), file),
            ByteReaderRef::new(native, reads),
        )
    };
    change_info_result(ship_vehicle_change_info(
        s, grffile, first, last, prop, &mut buf,
    ))
}

/// [`aircraft_vehicle_change_info`] for `AircraftVehicleChangeInfo`'s C++ caller.
///
/// # Safety
/// As [`openttd_rust_rail_vehicle_change_info`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_aircraft_vehicle_change_info(
    s: &Services,
    reads: &ReaderServices,
    file: *const GRFFile,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
) -> i32 {
    // SAFETY: The caller's contract.
    let (grffile, mut buf) = unsafe {
        (
            GRFFileRef::of(s.shared(), file),
            ByteReaderRef::new(native, reads),
        )
    };
    change_info_result(aircraft_vehicle_change_info(
        s, grffile, first, last, prop, &mut buf,
    ))
}

#[cfg(test)]
mod tests;
