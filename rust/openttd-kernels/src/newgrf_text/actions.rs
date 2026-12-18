/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act4.cpp`'s `FeatureNewName` (Action 0x04) and `newgrf/newgrf_act13.cpp`'s
//! `TranslateGRFStrings` (Action 0x13). Checked reads return to the native loader error frame;
//! earlier string publications remain visible if a later read fails.
//!
//! The loader's contract holds: the current file and config, the configs of `_grfconfig` and
//! the specs the current file lists are live while an action runs, and the loader's tables are
//! process-lifetime.
use super::{AddGRFString, add_grf_string};
use crate::bitmath_func::{clr_bit8, gb, has_bit};
use crate::debug::{Bytes, grf_msg};
use crate::math::is_inside_mm;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_class::{ClassIndex, ClassSpec, NewGRFClass};
use crate::newgrf_config::{GRFConfigFlag, GRFStatus};
use crate::newgrf_loading::{self as loading, Services, cur_grffile};
use crate::newgrf_station::StationClassID;
use crate::newgrf_text_type::GRFStringID;
use crate::station_cmd::RailSpec;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::string_validation::make_valid;
use crate::table::strings::{
    STR_NEWGRF_ERROR_AFTER_TRANSLATED_FILE, STR_NEWGRF_ERROR_LOAD_AFTER, STR_UNDEFINED,
};
use crate::vehicle_type::VehicleType;

/// `TranslateGRFStrings`: Action 0x13.
#[allow(
    unsafe_code,
    reason = "borrows the reader's string, live sprite data while the action runs"
)]
pub(crate) fn translate_grf_strings(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <13> <grfid> <num-ent> <offset> <text...>
    //
    // 4*B grfid     The GRFID of the file whose texts are to be translated
    // B   num-ent   Number of strings
    // W   offset    First text ID
    // S   text...   Zero-terminated strings

    let grfid = buf.read_dword()?;
    let c = crate::newgrf_config::get_grf_config(grfid, u32::MAX).cast_const();
    // SAFETY: The module's contract: a non-null config is live; each read ends with its
    // statement.
    if c.is_null()
        // SAFETY: The module's contract; the access ends with its statement.
        || (unsafe { (*c).status } != GRFStatus::GCS_INITIALISED
            // SAFETY: The module's contract; the access ends with its statement.
            && unsafe { (*c).status } != GRFStatus::GCS_ACTIVATED)
    {
        grf_msg!(
            7,
            "TranslateGRFStrings: GRFID 0x{:08X} unknown, skipping action 13",
            grfid.swap_bytes()
        );
        return Ok(());
    }

    // SAFETY: As above.
    if unsafe { (*c).status } == GRFStatus::GCS_INITIALISED {
        // If the file is not active but will be activated later, give an error
        // and disable this file.
        let error = loading::disable_grf(STR_NEWGRF_ERROR_LOAD_AFTER, None);

        let data = crate::strings_func::get_string(STR_NEWGRF_ERROR_AFTER_TRANSLATED_FILE, []);
        crate::newgrf_config::set_error_data(error, data.as_ref());

        return Ok(());
    }

    // Since no language id is supplied for with version 7 and lower NewGRFs, this string has
    // to be added as a generic string, thus the language id of 0x7F. For this to work
    // new_scheme has to be true as well, which will also be implicitly the case for version 8
    // and higher. A language id of 0x7F will be overridden by a non-generic id, so this will
    // not change anything if a string has been provided specifically for this language.
    let language = if cur_grffile(s).grf_version() >= 8 {
        buf.read_byte()?
    } else {
        0x7F
    };
    let num_strings = buf.read_byte()?;
    let first_id = buf.read_word()?;

    if !((first_id >= 0xD000 && i32::from(first_id) + i32::from(num_strings) <= 0xD400)
        || (first_id >= 0xD800 && i32::from(first_id) + i32::from(num_strings) <= 0xE000))
    {
        grf_msg!(
            7,
            "TranslateGRFStrings: Attempting to set out-of-range string IDs in action 13 (first: 0x{first_id:04X}, number: 0x{num_strings:02X})"
        );
        return Ok(());
    }

    for i in 0..u32::from(num_strings) {
        if !buf.has_data(1) {
            break;
        }
        let string = buf.read_string();
        // SAFETY: The reader's string is live sprite data while the action runs.
        let string = unsafe { crate::utf8::borrow(string.0, string.1) };

        if string.is_empty() {
            grf_msg!(7, "TranslateGRFString: Ignoring empty string.");
            continue;
        }

        add_grf_string(
            s.text(),
            &AddGRFString {
                grfid,
                stringid: GRFStringID::from_base(u32::from(first_id) + i),
                langid_to_add: language,
                new_scheme: true,
                allow_newlines: true,
                text_to_add: string,
                def_string: STR_UNDEFINED,
            },
        );
    }
    Ok(())
}

/// `FeatureNewName`: Action 0x04.
#[allow(
    unsafe_code,
    reason = "borrows the reader's string and reads the loader's current config; reads and writes spec records through C++ pointers (the module's contract)"
)]
#[allow(
    clippy::too_many_lines,
    reason = "the original's switch over the features and the ID ranges"
)]
pub(crate) fn feature_new_name(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <04> <veh-type> <language-id> <num-veh> <offset> <data...>
    //
    // B veh-type      see action 0 (as 00..07, + 0A
    //                 But IF veh-type = 48, then generic text
    // B language-id   If bit 6 is set, This is the extended language scheme,
    //                 with up to 64 language.
    //                 Otherwise, it is a mapping where set bits have meaning
    //                 0 = american, 1 = english, 2 = german, 3 = french, 4 = spanish
    //                 Bit 7 set means this is a generic text, not a vehicle one (or else)
    // B num-veh       number of vehicles which are getting a new name
    // B/W offset      number of the first vehicle that gets a new name
    //                 Byte : ID of vehicle to change
    //                 Word : ID of string to change/add
    // S data          new texts, each of them zero-terminated, after
    //                 which the next name begins.

    let grffile = cur_grffile(s);
    let new_scheme = grffile.grf_version() >= 7;

    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
    if feature >= GrfSpecFeature::GSF_END && feature != GrfSpecFeature::GSF_ORIGINAL_STRINGS {
        grf_msg!(
            1,
            "FeatureNewName: Unsupported feature 0x{:02X}, skipping",
            feature.to_underlying()
        );
        return Ok(());
    }

    let mut lang = buf.read_byte()?;
    let num = buf.read_byte()?;
    let generic = has_bit(lang, 7);
    let mut id: u16 = if generic {
        buf.read_word()?
    } else if feature <= GrfSpecFeature::GSF_AIRCRAFT || feature == GrfSpecFeature::GSF_BADGES {
        buf.read_extended_byte()?
    } else {
        u16::from(buf.read_byte()?)
    };

    clr_bit8(&mut lang, 7);

    let endid = id.wrapping_add(u16::from(num));

    grf_msg!(
        6,
        "FeatureNewName: About to rename engines {}..{} (feature 0x{:02X}) in language 0x{:02X}",
        id,
        endid,
        feature.to_underlying(),
        lang
    );

    // Feature overlay to make non-generic strings unique in their feature. We use feature + 1 so that generic strings stay as they are.
    let feature_overlay: u32 = if generic {
        0
    } else {
        (u32::from(feature.to_underlying()) + 1) << 16
    };

    let specs = s.shared().specs();
    let add = |stringid: u32, new_scheme: bool, allow_newlines: bool, name: &[u8], def_string| {
        add_grf_string(
            s.text(),
            &AddGRFString {
                grfid: grffile.grfid(),
                stringid: GRFStringID::from_base(stringid),
                langid_to_add: lang,
                new_scheme,
                allow_newlines,
                text_to_add: name,
                def_string,
            },
        )
    };

    while id < endid && buf.has_data(1) {
        let name = buf.read_string();
        // SAFETY: The reader's string is live sprite data while the action runs.
        let name = unsafe { crate::utf8::borrow(name.0, name.1) };
        grf_msg!(
            8,
            "FeatureNewName: 0x{:04X} <- {}",
            id,
            Bytes(&make_valid(
                name,
                StringValidationSettings::from_element(
                    StringValidationSetting::ReplaceWithQuestionMark
                )
            ))
        );

        match feature {
            GrfSpecFeature::GSF_TRAINS
            | GrfSpecFeature::GSF_ROADVEHICLES
            | GrfSpecFeature::GSF_SHIPS
            | GrfSpecFeature::GSF_AIRCRAFT => {
                if generic {
                    add(u32::from(id), new_scheme, true, name, STR_UNDEFINED);
                } else {
                    // SAFETY: The module's contract: the current config is live.
                    let static_access = unsafe {
                        (*loading::cur_grfconfig())
                            .flags
                            .test(GRFConfigFlag::Static)
                    };
                    if let Some(e) = crate::engine_loading::get_new_engine(
                        s.engine(),
                        grffile,
                        VehicleType::from_underlying(feature.to_underlying()),
                        id,
                        static_access,
                    ) {
                        let string = add(
                            feature_overlay
                                | u32::from(
                                    crate::engine_capabilities::index(s.engine().capabilities, e)
                                        .base(),
                                ),
                            new_scheme,
                            false,
                            name,
                            e.info().string_id(),
                        );
                        e.info().set_string_id(string);
                    }
                }
            }

            GrfSpecFeature::GSF_BADGES => {
                if generic {
                    add(u32::from(id), new_scheme, true, name, STR_UNDEFINED);
                } else {
                    match grffile.badge_map_find(id) {
                        None => grf_msg!(
                            1,
                            "FeatureNewName: Attempt to name undefined badge 0x{:X}, ignoring",
                            id
                        ),
                        Some(found) => {
                            let badge = crate::newgrf_badge::get_badge(found);
                            crate::raw_field::write_field!(
                                badge,
                                name,
                                add(
                                    feature_overlay | u32::from(id),
                                    true,
                                    false,
                                    name,
                                    STR_UNDEFINED,
                                )
                            );
                        }
                    }
                }
            }

            _ => {
                if is_inside_mm(usize::from(id), 0xD000, 0xD400)
                    || is_inside_mm(usize::from(id), 0xD800, 0x10000)
                {
                    add(u32::from(id), new_scheme, true, name, STR_UNDEFINED);
                } else {
                    let local = gb(u32::from(id), 0, 8) as usize;
                    match gb(u32::from(id), 8, 8) {
                        0xC4 => {
                            // Station class name
                            let spec = if local < grffile.stations_size() {
                                grffile.stations_get(local)
                            } else {
                                std::ptr::null_mut()
                            };
                            if spec.is_null() {
                                grf_msg!(
                                    1,
                                    "FeatureNewName: Attempt to name undefined station 0x{:X}, ignoring",
                                    local
                                );
                            } else {
                                // SAFETY: The module's contract: the spec is live, and so is its
                                // class table.
                                let class_index = StationClassID::from_index(unsafe {
                                    (RailSpec::services().class_index)(spec)
                                });
                                let string =
                                    add(u32::from(id), new_scheme, false, name, STR_UNDEFINED);
                                NewGRFClass::<RailSpec>::get(class_index).set_name(string);
                            }
                        }

                        0xC5 => {
                            // Station name
                            let spec = if local < grffile.stations_size() {
                                grffile.stations_get(local)
                            } else {
                                std::ptr::null_mut()
                            };
                            if spec.is_null() {
                                grf_msg!(
                                    1,
                                    "FeatureNewName: Attempt to name undefined station 0x{:X}, ignoring",
                                    local
                                );
                            } else {
                                let string =
                                    add(u32::from(id), new_scheme, false, name, STR_UNDEFINED);
                                // SAFETY: The module's contract: the spec is live.
                                unsafe {
                                    (specs.station().name)(spec).write(string.base());
                                }
                            }
                        }

                        0xC7 => {
                            // Airporttile name
                            let spec = if local < grffile.airtspec_size() {
                                grffile.airtspec_get(local)
                            } else {
                                std::ptr::null_mut()
                            };
                            if spec.is_null() {
                                grf_msg!(
                                    1,
                                    "FeatureNewName: Attempt to name undefined airport tile 0x{:X}, ignoring",
                                    local
                                );
                            } else {
                                let string =
                                    add(u32::from(id), new_scheme, false, name, STR_UNDEFINED);
                                // SAFETY: The module's contract: the spec is live.
                                unsafe {
                                    (specs.airport_tile().name)(spec).write(string.base());
                                }
                            }
                        }

                        0xC9 => {
                            // House name
                            let spec = if local < grffile.housespec_size() {
                                grffile.housespec_get(local)
                            } else {
                                std::ptr::null_mut()
                            };
                            if spec.is_null() {
                                grf_msg!(
                                    1,
                                    "FeatureNewName: Attempt to name undefined house 0x{:X}, ignoring.",
                                    local
                                );
                            } else {
                                let string =
                                    add(u32::from(id), new_scheme, false, name, STR_UNDEFINED);
                                // SAFETY: The module's contract: the spec is live.
                                unsafe {
                                    (*spec).building_name = string;
                                }
                            }
                        }

                        _ => grf_msg!(7, "FeatureNewName: Unsupported ID (0x{:04X})", id),
                    }
                }
            }
        }
        id = id.wrapping_add(1);
    }
    Ok(())
}
