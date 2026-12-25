/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for global variables (`newgrf/newgrf_act0_globalvar.cpp`):
//! `GlobalVarChangeInfo`, `GlobalVarReserveInfo`, `LoadBadgeTranslationTable` and
//! `ReadDWordAsString`. `LoadTranslationTable` is `newgrf_translation.rs`'s.
//!
//! The bodies run under the loader's contract (`newgrf_loading.rs`'s module comment). The
//! snow line record the snow-line property fills is a C++ allocation that only this body
//! reaches until `SetSnowLine` takes it, written by field-sized stores.
use crate::bitmath_func::gb;
use crate::currency::{Currencies, currency_spec, get_newgrf_currency_id_converted};
use crate::debug::{Bytes, grf_msg};
use crate::economy_type::{MAX_PRICE_MODIFIER, Price};
use crate::engine_loading::set_new_grf_override;
use crate::language::{MAX_NUM_CASES, MAX_NUM_GENDERS, get_language};
use crate::newgrf::GRFFileRef;
use crate::newgrf_badge::get_or_create_badge;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::Services;
use crate::newgrf_stringmapping::{MappingFunc, add_string_for_mapping_func};
use crate::newgrf_text_type::{GRFStringID, NFO_UTF8_IDENTIFIER};
use crate::newgrf_translation::load_translation_table;
use crate::services::Services as Shared;
use crate::settings_type::settings_game;
use crate::snow_line::{
    SNOW_LINE_DAYS, SNOW_LINE_MONTHS, SnowLine, is_snow_line_set, set_snow_line,
};
use crate::string_validation::{str_make_valid, str_make_valid_fixed};
use crate::strings_type::{MAX_LANG, StringID};
use crate::table::strings::LANGUAGE_MAX_PLURAL;
use crate::timer_game_calendar::CalendarYear;
use std::ffi::c_void;

/// `LoadBadgeTranslationTable`: load the badge translation table, `grffile`'s `badge_list`.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the badge GetOrCreateBadge returns"
)]
fn load_badge_translation_table(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    buf: &mut ByteReader,
    name: &[u8],
) -> ChangeInfoResult {
    if first != 0 && first as usize != grffile.badge_list_size() {
        grf_msg!(
            1,
            "LoadBadgeTranslationTable: {} translation table must start at zero or {}",
            Bytes(name),
            grffile.badge_list_size()
        );
        return ChangeInfoResult::CIR_INVALID_ID;
    }

    if first == 0 {
        grffile.badge_list_clear();
    }
    grffile.badge_list_reserve(last as usize);
    for _id in first..last {
        let label = buf.read_string_bytes();
        let index = crate::raw_field::read_field!(get_or_create_badge(label), index);
        grffile.badge_list_push_back(index);
    }

    ChangeInfoResult::CIR_SUCCESS
}

/// `ReadDWordAsString`: read four bytes as a string, made valid. Returns the bytes and their
/// length, in place as the original's short strings are.
fn read_dword_as_string(reader: &mut ByteReader) -> Result<([u8; 4], usize), OTTDByteReaderSignal> {
    let mut output = [0; 4];
    for byte in &mut output {
        *byte = reader.read_byte()?;
    }
    Ok(str_make_valid_fixed(&output))
}

/// The lambda of property 0x0A, with the currency's index as its capture:
/// `_currency_specs[curidx].name = str; _currency_specs[curidx].code.clear()`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the capture holds an index below CURRENCY_END"
)]
fn store_currency_name(shared: &Shared, curidx: *mut c_void, str: StringID) {
    let currency = currency_spec(shared, curidx.addr() as u32);
    currency.set_name(str);
    currency.code_clear();
}

/// `GlobalVarChangeInfo`: define properties for global variables.
/// @param first ID of the first global var.
/// @param last ID of the last global var.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::too_many_lines,
    reason = "one original body, GlobalVarChangeInfo (newgrf/newgrf_act0_globalvar.cpp)"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "GetNewgrfCurrencyIdConverted's uint8_t parameter, the int8_t price multiplier \
              and its Price index below PR_END, the uint16_t rate, the uint8_t separator byte and symbol_pos, and the int32_t year"
)]
pub(crate) fn global_var_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    // Properties which are handled as a whole
    match prop {
        // Cargo Translation Table; loading during both reservation and activation stage (in case it is selected depending on defined cargos)
        0x09 => {
            /* Explicitly defined cargo translation table means it's no longer a fallback list. LoadTranslationTable erases any existing list. */
            grffile.set_cargo_list_is_fallback(false);
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::cargo_list_table,
                first,
                last,
                b"Cargo",
            );
        }

        // Rail type translation table; loading during both reservation and activation stage (in case it is selected depending on defined railtypes)
        0x12 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::railtype_list_table,
                first,
                last,
                b"Rail type",
            );
        }

        // Road type translation table; loading during both reservation and activation stage (in case it is selected depending on defined roadtypes)
        0x16 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::roadtype_list_table,
                first,
                last,
                b"Road type",
            );
        }

        // Tram type translation table; loading during both reservation and activation stage (in case it is selected depending on defined tramtypes)
        0x17 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::tramtype_list_table,
                first,
                last,
                b"Tram type",
            );
        }

        // Badge translation table
        0x18 => {
            return Ok(load_badge_translation_table(
                grffile, first, last, buf, b"Badge",
            ));
        }

        _ => {}
    }

    let shared = grffile.shared();
    let currency_end = u32::from(Currencies::CURRENCY_END.to_underlying());

    // Properties which are handled per item
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    for id in first..last {
        match prop {
            // Cost base factor
            0x08 => {
                let factor = i32::from(buf.read_byte()?);

                if id < u32::from(Price::PR_END.to_underlying()) {
                    grffile.set_price_base_multipliers(
                        Price::from_underlying(id as u8),
                        (factor - 8).min(MAX_PRICE_MODIFIER) as i8,
                    );
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Price {} out of range, ignoring",
                        id
                    );
                }
            }

            // Currency display names
            0x0A => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                if curidx < currency_end {
                    add_string_for_mapping_func(
                        grffile,
                        GRFStringID::from_base(u32::from(buf.read_word()?)),
                        MappingFunc {
                            call: store_currency_name,
                            capture: std::ptr::without_provenance_mut(curidx as usize),
                        },
                    );
                } else {
                    buf.read_word()?;
                }
            }

            // Currency multipliers
            0x0B => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                let rate = buf.read_dword()?;

                if curidx < currency_end {
                    /* TTDPatch uses a multiple of 1000 for its conversion calculations,
                     * which OTTD does not. For this reason, divide grf value by 1000,
                     * to be compatible */
                    currency_spec(shared, curidx).set_rate((rate / 1000) as u16);
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Currency multipliers {} out of range, ignoring",
                        curidx
                    );
                }
            }

            // Currency options
            0x0C => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                let options = u32::from(buf.read_word()?);

                if curidx < currency_end {
                    let currency = currency_spec(shared, curidx);
                    let (separator, length) = str_make_valid_fixed::<1>(&[gb(options, 0, 8) as u8]);
                    currency.set_separator(&separator[..length]);
                    /* By specifying only one bit, we prevent errors,
                     * since newgrf specs said that only 0 and 1 can be set for symbol_pos */
                    currency.set_symbol_pos(gb(options, 8, 1) as u8);
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Currency option {} out of range, ignoring",
                        curidx
                    );
                }
            }

            // Currency prefix symbol
            0x0D => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                let (prefix, length) = read_dword_as_string(buf)?;

                if curidx < currency_end {
                    currency_spec(shared, curidx).set_prefix(&prefix[..length]);
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Currency symbol {} out of range, ignoring",
                        curidx
                    );
                }
            }

            // Currency suffix symbol
            0x0E => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                let (suffix, length) = read_dword_as_string(buf)?;

                if curidx < currency_end {
                    currency_spec(shared, curidx).set_suffix(&suffix[..length]);
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Currency symbol {} out of range, ignoring",
                        curidx
                    );
                }
            }

            //  Euro introduction dates
            0x0F => {
                let curidx = u32::from(get_newgrf_currency_id_converted(id as u8));
                let year_euro = CalendarYear::from_base(i32::from(buf.read_word()?));

                if curidx < currency_end {
                    currency_spec(shared, curidx).set_to_euro(year_euro);
                } else {
                    grf_msg!(
                        1,
                        "GlobalVarChangeInfo: Euro intro date {} out of range, ignoring",
                        curidx
                    );
                }
            }

            // Snow line height table
            0x10 => snow_line_table(grffile, last, buf)?,

            // GRF match for engine allocation
            0x11 => {
                /* This is loaded during the reservation stage, so just skip it here. */
                /* Each entry is 8 bytes. */
                buf.skip(8)?;
            }

            // 0x13: Gender translation table
            // 0x14: Case translation table
            // 0x15: Plural form translation
            0x13..=0x15 => language_property(grffile, id, prop, buf)?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// Property 0x10 of `GlobalVarChangeInfo`: the snow line height table.
#[allow(
    unsafe_code,
    reason = "stores to the record the snow line table allocated, which only this body reaches"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "each level's uint8_t store of the int product (newgrf/newgrf_act0_globalvar.cpp)"
)]
fn snow_line_table(
    grffile: GRFFileRef<'_>,
    last: u32,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    let shared = grffile.shared();
    if last > 1 || is_snow_line_set() {
        grf_msg!(
            1,
            "GlobalVarChangeInfo: The snowline can only be set once ({})",
            last
        );
    } else if buf.remaining() < SNOW_LINE_MONTHS * SNOW_LINE_DAYS {
        grf_msg!(
            1,
            "GlobalVarChangeInfo: Not enough entries set in the snowline table ({})",
            buf.remaining()
        );
    } else {
        let snow_line: *mut SnowLine = (shared.snow_line_support.create)();

        for i in 0..SNOW_LINE_MONTHS {
            for j in 0..SNOW_LINE_DAYS {
                let mut level = buf.read_byte()?;
                if grffile.grf_version() >= 8 {
                    if level != 0xFF {
                        level = (i32::from(level)
                            * (1 + i32::from(settings_game().construction.map_height_limit.get()))
                            / 256) as u8;
                    }
                } else if level >= 128 {
                    // no snow
                    level = 0xFF;
                } else {
                    level = (i32::from(level)
                        * (1 + i32::from(settings_game().construction.map_height_limit.get()))
                        / 128) as u8;
                }

                // SAFETY: The module's contract: the record is live and only this body reaches
                // it; each access is a field-sized load or store, and no reference is formed.
                unsafe {
                    (&raw mut (*snow_line).table[i][j]).write(level);
                    let highest = &raw mut (*snow_line).highest_value;
                    highest.write(highest.read().max(level));
                    let lowest = &raw mut (*snow_line).lowest_value;
                    lowest.write(lowest.read().min(level));
                }
            }
        }
        // SAFETY: The record is the allocation `create` returned, whose ownership passes to
        // `_snow_line`.
        unsafe { set_snow_line(&shared.snow_line_support, snow_line) };
    }
    Ok(())
}

/// Properties 0x13 (gender translation table), 0x14 (case translation table) and 0x15
/// (plural form translation) of `GlobalVarChangeInfo`, for the language `id`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetLanguage's uint8_t parameter and the language map's uint8_t key, for an index below MAX_LANG"
)]
fn language_property(
    grffile: GRFFileRef<'_>,
    id: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    let curidx = id; // The current index, i.e. language.
    let lang = if curidx < MAX_LANG {
        get_language(grffile.shared(), curidx as u8)
    } else {
        None
    };
    let Some(lang) = lang else {
        grf_msg!(
            1,
            "GlobalVarChangeInfo: Language {} is not known, ignoring",
            curidx
        );
        // Skip over the data.
        if prop == 0x15 {
            buf.read_byte()?;
        } else {
            while buf.read_byte()? != 0 {
                buf.read_string();
            }
        }
        return Ok(());
    };

    if prop == 0x15 {
        let plural_form = u32::from(buf.read_byte()?);
        if plural_form >= LANGUAGE_MAX_PLURAL {
            grf_msg!(
                1,
                "GlobalVarChanceInfo: Plural form {} is out of range, ignoring",
                plural_form
            );
        } else {
            grffile.set_language_map_plural_form(curidx as u8, plural_form.cast_signed());
        }
        return Ok(());
    }

    let mut newgrf_id = buf.read_byte()?; // The NewGRF (custom) identifier.
    while newgrf_id != 0 {
        let mut name = buf.read_string_bytes(); // The name for the OpenTTD identifier.

        /* We'll just ignore the UTF8 identifier character. This is (fairly)
         * safe as OpenTTD's strings gender/cases are usually in ASCII which
         * is just a subset of UTF8, or they need the bigger UTF8 characters
         * such as Cyrillic. Thus we will simply assume they're all UTF8. */
        let decoded = crate::utf8::decode(name);
        if decoded.codepoint == NFO_UTF8_IDENTIFIER {
            name = &name[decoded.length..];
        }

        if prop == 0x13 {
            let openttd_id = lang.get_gender_index(name);
            if openttd_id >= MAX_NUM_GENDERS {
                grf_msg!(
                    1,
                    "GlobalVarChangeInfo: Gender name {} is not known, ignoring",
                    Bytes(&str_make_valid(name))
                );
            } else {
                grffile.language_map_gender_map_push_back(curidx as u8, newgrf_id, openttd_id);
            }
        } else {
            let openttd_id = lang.get_case_index(name);
            if openttd_id >= MAX_NUM_CASES {
                grf_msg!(
                    1,
                    "GlobalVarChangeInfo: Case name {} is not known, ignoring",
                    Bytes(&str_make_valid(name))
                );
            } else {
                grffile.language_map_case_map_push_back(curidx as u8, newgrf_id, openttd_id);
            }
        }
        newgrf_id = buf.read_byte()?;
    }
    Ok(())
}

/// `GlobalVarReserveInfo`: the reservation stage of the global variable properties.
///
/// `grffile` is `_cur_gps.grffile`.
pub(crate) fn global_var_reserve_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    // Properties which are handled as a whole
    match prop {
        // Cargo Translation Table; loading during both reservation and activation stage (in case it is selected depending on defined cargos)
        0x09 => {
            /* Explicitly defined cargo translation table means it's no longer a fallback list. LoadTranslationTable erases any existing list. */
            grffile.set_cargo_list_is_fallback(false);
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::cargo_list_table,
                first,
                last,
                b"Cargo",
            );
        }

        // Rail type translation table; loading during both reservation and activation stage (in case it is selected depending on defined railtypes)
        0x12 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::railtype_list_table,
                first,
                last,
                b"Rail type",
            );
        }

        // Road type translation table; loading during both reservation and activation stage (in case it is selected depending on defined roadtypes)
        0x16 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::roadtype_list_table,
                first,
                last,
                b"Road type",
            );
        }

        // Tram type translation table; loading during both reservation and activation stage (in case it is selected depending on defined tramtypes)
        0x17 => {
            return load_translation_table(
                s.engine(),
                buf,
                grffile,
                GRFFileRef::tramtype_list_table,
                first,
                last,
                b"Tram type",
            );
        }

        // Badge translation table
        0x18 => {
            return Ok(load_badge_translation_table(
                grffile, first, last, buf, b"Badge",
            ));
        }

        _ => {}
    }

    // Properties which are handled per item
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    for _id in first..last {
        match prop {
            0x08 // Cost base factor
            | 0x15 // Plural form translation
            => {
                buf.read_byte()?;
            }

            0x0A // Currency display names
            | 0x0C // Currency options
            | 0x0F // Euro introduction dates
            => {
                buf.read_word()?;
            }

            0x0B // Currency multipliers
            | 0x0D // Currency prefix symbol
            | 0x0E // Currency suffix symbol
            => {
                buf.read_dword()?;
            }

            // Snow line height table
            0x10 => buf.skip(SNOW_LINE_MONTHS * SNOW_LINE_DAYS)?,

            // GRF match for engine allocation
            0x11 => {
                let s = buf.read_dword()?;
                let t = buf.read_dword()?;
                set_new_grf_override(s, t);
            }

            0x13 // Gender translation table
            | 0x14 // Case translation table
            => {
                while buf.read_byte()? != 0 {
                    buf.read_string();
                }
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
