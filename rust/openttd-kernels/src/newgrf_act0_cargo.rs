/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for cargoes (`newgrf/newgrf_act0_cargo.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). The cargo
//! specs are `CargoSpec::array`'s (`cargotype.rs`), which lives for the process.
use crate::cargo_registry::{
    build_cargo_label_map, cargo_mask_clr_bit, cargo_mask_set_bit, get_cargo_translation_table,
    services,
};
use crate::cargo_type::{CargoLabel, CargoType};
use crate::cargotype::{
    CargoClasses, CargoSpecRef, TownAcceptanceEffect, TownProductionEffect, cargo_spec_get,
};
use crate::debug::grf_msg;
use crate::newgrf::GRFFileRef;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::CargoCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_stringmapping::{MappingFunc, add_string_for_mapping_func};
use crate::newgrf_text_type::GRFStringID;
use crate::services::Services as Shared;
use crate::strings_type::StringID;
use std::ffi::c_void;

/// `MaybeInstallFallbackCargoLabel`: install cargo label in a fallback cargo list, if a
/// `NewGRF`-defined cargo list is not present. This allows this `NewGRF` to use its
/// self-defined cargo types without needing an explicit translation table.
/// @param id ID of the cargo.
/// @param last ID of the last cargo being set up.
/// @param label Label to install.
///
/// `grffile` is `_cur_gps.grffile`.
fn maybe_install_fallback_cargo_label(
    grffile: GRFFileRef<'_>,
    id: u32,
    last: u32,
    label: CargoLabel,
) {
    if grffile.cargo_list().size == 0 {
        // Cargo translation table isn't configured yet, assume it won't be and configure the cargo list as a fallback list.
        let default_cargo_list = get_cargo_translation_table(grffile);
        grffile.cargo_list_assign(default_cargo_list);
        grffile.set_cargo_list_is_fallback(true);
    }

    if grffile.cargo_list_is_fallback() {
        // Automatically fill fallback cargo list with the defined label, resizing as needed.
        let last = last as usize;
        if grffile.cargo_list().size < last {
            grffile.cargo_list_resize(last, CargoLabel::CT_INVALID);
        }
        grffile.set_cargo_list(id, label);
    }
}

/// `AddStringForMapping(source, &cs->name)` and its kin: a mapping that stores through one
/// of the spec's string setters, `store`, with the spec as its capture.
fn add_cargo_string(
    grffile: GRFFileRef<'_>,
    source: GRFStringID,
    cs: CargoSpecRef<'_>,
    call: fn(&Shared, *mut c_void, StringID),
) {
    add_string_for_mapping_func(
        grffile,
        source,
        MappingFunc {
            call,
            capture: cs.as_ptr().cast_mut().cast(),
        },
    );
}

/// The spec a cargo string mapping captured.
fn captured(capture: *mut c_void) -> CargoSpecRef<'static> {
    CargoSpecRef::of(services(), capture.cast_const().cast())
}

/// `cs->name = str`.
fn store_name(_: &Shared, capture: *mut c_void, str: StringID) {
    captured(capture).set_name(str);
}

/// `cs->name_single = str`.
fn store_name_single(_: &Shared, capture: *mut c_void, str: StringID) {
    captured(capture).set_name_single(str);
}

/// `cs->units_volume = str`.
fn store_units_volume(_: &Shared, capture: *mut c_void, str: StringID) {
    captured(capture).set_units_volume(str);
}

/// `cs->quantifier = str`.
fn store_quantifier(_: &Shared, capture: *mut c_void, str: StringID) {
    captured(capture).set_quantifier(str);
}

/// `cs->abbrev = str`.
fn store_abbrev(_: &Shared, capture: *mut c_void, str: StringID) {
    captured(capture).set_abbrev(str);
}

/// A string property's `GRFStringID{buf.ReadWord()}`.
fn grf_string_id(buf: &mut ByteReader) -> Result<GRFStringID, OTTDByteReaderSignal> {
    Ok(GRFStringID::from_base(u32::from(buf.read_word()?)))
}

/// `CargoReserveInfo`: define properties for cargoes.
/// @param first ID of the first cargo.
/// @param last ID of the last cargo.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::too_many_lines,
    reason = "one original body, CargoReserveInfo (newgrf/newgrf_act0_cargo.cpp)"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "CargoSpec::Get(id) for an id below NUM_CARGO, and the int32_t initial_payment from ReadDWord"
)]
pub(crate) fn cargo_reserve_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    let num_cargo = u32::from(CargoType::NUM_CARGO.base());

    if last > num_cargo {
        grf_msg!(
            2,
            "CargoChangeInfo: Cargo type {} out of range (max {})",
            last,
            num_cargo - 1
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        let cs = cargo_spec_get(services(), CargoType::from_base(id as u8));

        match prop {
            // Bit number of cargo
            0x08 => {
                cs.set_bitnum(buf.read_byte()?);
                if cs.is_valid() {
                    cs.set_grffile(grffile.as_ptr());
                    cargo_mask_set_bit(CargoType::from_base(id as u8));
                } else {
                    cargo_mask_clr_bit(CargoType::from_base(id as u8));
                }
                build_cargo_label_map();
            }

            // String ID for cargo type name
            0x09 => add_cargo_string(grffile, grf_string_id(buf)?, cs, store_name),

            // String for 1 unit of cargo
            0x0A => add_cargo_string(grffile, grf_string_id(buf)?, cs, store_name_single),

            // String for singular quantity of cargo (e.g. 1 tonne of coal)
            // String for cargo units
            0x0B | 0x1B => {
                /* String for units of cargo. This is different in OpenTTD
                 * (e.g. tonnes) to TTDPatch (e.g. {COMMA} tonne of coal).
                 * Property 1B is used to set OpenTTD's behaviour. */
                add_cargo_string(grffile, grf_string_id(buf)?, cs, store_units_volume);
            }

            // String for plural quantity of cargo (e.g. 10 tonnes of coal)
            // String for any amount of cargo
            0x0C | 0x1C => {
                /* Strings for an amount of cargo. This is different in OpenTTD
                 * (e.g. {WEIGHT} of coal) to TTDPatch (e.g. {COMMA} tonnes of coal).
                 * Property 1C is used to set OpenTTD's behaviour. */
                add_cargo_string(grffile, grf_string_id(buf)?, cs, store_quantifier);
            }

            // String for two letter cargo abbreviation
            0x0D => add_cargo_string(grffile, grf_string_id(buf)?, cs, store_abbrev),

            // Sprite ID for cargo icon
            0x0E => cs.set_sprite(u32::from(buf.read_word()?)),

            // Weight of one unit of cargo
            0x0F => cs.set_weight(buf.read_byte()?),

            // Used for payment calculation
            0x10 => cs.set_transit_periods(0, buf.read_byte()?),

            // Used for payment calculation
            0x11 => cs.set_transit_periods(1, buf.read_byte()?),

            // Base cargo price
            0x12 => cs.set_initial_payment(buf.read_dword()? as i32),

            // Colour for station rating bars
            0x13 => cs.set_rating_colour(buf.read_byte()?),

            // Colour for cargo graph
            0x14 => cs.set_legend_colour(buf.read_byte()?),

            // Freight status
            0x15 => cs.set_is_freight(buf.read_byte()? != 0),

            // Cargo classes
            0x16 => cs.set_classes(CargoClasses::from_base(buf.read_word()?)),

            // Cargo label
            0x17 => {
                let label = CargoLabel::from_base(buf.read_dword()?.swap_bytes());
                cs.set_label(label);
                build_cargo_label_map();
                maybe_install_fallback_cargo_label(grffile, id, last, label);
            }

            // Town growth substitute type
            0x18 => {
                let substitute_type = buf.read_byte()?;

                cs.set_town_acceptance_effect(match substitute_type {
                    0x00 => TownAcceptanceEffect::TAE_PASSENGERS,
                    0x02 => TownAcceptanceEffect::TAE_MAIL,
                    0x05 => TownAcceptanceEffect::TAE_GOODS,
                    0x09 => TownAcceptanceEffect::TAE_WATER,
                    0x0B => TownAcceptanceEffect::TAE_FOOD,
                    0xFF => TownAcceptanceEffect::TAE_NONE,
                    _ => {
                        grf_msg!(
                            1,
                            "CargoChangeInfo: Unknown town growth substitute value {}, setting to none.",
                            substitute_type
                        );
                        TownAcceptanceEffect::TAE_NONE
                    }
                });
            }

            // Town growth coefficient
            0x19 => {
                buf.read_word()?;
            }

            // Bitmask of callbacks to use
            0x1A => cs.set_callback_mask(CargoCallbackMasks::from_base(buf.read_byte()?)),

            // Vehicle capacity multiplier
            0x1D => cs.set_multiplier(buf.read_word()?.max(1)),

            // Town production substitute type
            0x1E => {
                let substitute_type = buf.read_byte()?;

                cs.set_town_production_effect(match substitute_type {
                    0x00 => TownProductionEffect::TPE_PASSENGERS,
                    0x02 => TownProductionEffect::TPE_MAIL,
                    0xFF => TownProductionEffect::TPE_NONE,
                    _ => {
                        grf_msg!(
                            1,
                            "CargoChangeInfo: Unknown town production substitute value {}, setting to none.",
                            substitute_type
                        );
                        TownProductionEffect::TPE_NONE
                    }
                });
            }

            // Town production multiplier
            0x1F => cs.set_town_production_multiplier(buf.read_word()?.max(1)),

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
