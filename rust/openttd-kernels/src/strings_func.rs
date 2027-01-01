/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to I/O of strings (`strings_func.h`).
//!
//! [`get_string`] formats in `strings.rs`, and [`get_encoded_string`] encodes in `encoded.rs`.

use crate::encoded::{self, Descriptor};
use crate::services_assert::{asserting, native_assert};
use crate::strings::get_string_with_params;
use crate::strings_internal::StringParameter;
use crate::strings_type::{
    EncodedString, StringID, StringIndexInTab, StringParameterData, StringTab, TAB_SIZE,
    TAB_SIZE_BITS, TAB_SIZE_GAMESCRIPT, TAB_SIZE_NEWGRF,
};
use std::ffi::c_void;

/// `GetStringTab`: extract the `StringTab` from a `StringID`.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the original's `(StringTab)` cast of `str >> TAB_SIZE_BITS`"
)]
pub fn get_string_tab(str: StringID) -> StringTab {
    let result = StringTab::from_underlying((str.base() >> TAB_SIZE_BITS) as u8);
    if result >= StringTab::TEXT_TAB_NEWGRF_START {
        return StringTab::TEXT_TAB_NEWGRF_START;
    }
    if result >= StringTab::TEXT_TAB_GAMESCRIPT_START {
        return StringTab::TEXT_TAB_GAMESCRIPT_START;
    }
    result
}

/// `GetStringIndex`: extract the `StringIndex` from a `StringID`.
#[must_use]
pub fn get_string_index(str: StringID) -> StringIndexInTab {
    StringIndexInTab::from_base(
        str.base()
            .wrapping_sub(u32::from(get_string_tab(str).to_underlying()) << TAB_SIZE_BITS),
    )
}

/// `MakeStringID`: create a `StringID` from the string tab `tab` and the index `index` of the
/// string within that tab.
#[must_use]
pub fn make_string_id(tab: StringTab, index: StringIndexInTab) -> StringID {
    if tab == StringTab::TEXT_TAB_NEWGRF_START {
        native_assert!(index < TAB_SIZE_NEWGRF);
    } else if tab == StringTab::TEXT_TAB_GAMESCRIPT_START {
        native_assert!(index < TAB_SIZE_GAMESCRIPT);
    } else {
        native_assert!(tab < StringTab::TEXT_TAB_END);
        native_assert!(index < TAB_SIZE);
    }
    StringID::from_base(
        (u32::from(tab.to_underlying()) << TAB_SIZE_BITS).wrapping_add(index.base()),
    )
}

/// `PackVelocity`: pack velocity and vehicle type for use with `SCC_VELOCITY` string parameter.
/// `speed` is the display speed and `type` the type of the vehicle for the parameter.
#[must_use]
pub fn pack_velocity(speed: u32, r#type: crate::vehicle_type::VehicleType) -> u64 {
    // Vehicle type is a byte, so packed into the top 8 bits of the 64-bit parameter, although only
    // values from 0-3 are relevant.
    u64::from(speed) | u64::from(r#type.to_underlying()) << 56
}

/// `GetEncodedStringIfValid`: encode a string with no parameters into an encoded string, if the
/// string id is valid.
pub(crate) fn get_encoded_string_if_valid(str: StringID) -> EncodedString {
    if str == StringID::INVALID_STRING_ID {
        return EncodedString::default();
    }
    get_encoded_string(str, &[])
}

/// `GetEncodedString`: encode a string with its parameters into an encoded string.
/// The encoded string can be stored and decoded later without requiring parameters to be
/// stored separately.
#[must_use]
pub fn get_encoded_string(id: StringID, params: &[StringParameterData<'_>]) -> EncodedString {
    encode(id, params.iter().copied())
}

/// `GetEncodedStringWithArgs`: as [`get_encoded_string`].
pub(crate) fn get_encoded_string_with_args(
    id: StringID,
    params: &[StringParameter<'_>],
) -> EncodedString {
    encode(id, params.iter().map(StringParameter::data))
}

/// Encode, with the original's check that a string parameter is not itself encoded.
fn encode<'t>(
    id: StringID,
    params: impl IntoIterator<Item = StringParameterData<'t>>,
) -> EncodedString {
    let result = encoded::get_encoded_string_with_args(id, params, asserting());
    encoded::assert_encoded_result(&result);
    EncodedString::from_encoded(result.into_bytes())
}

/// `GetString(string, args...)`: get a parsed string with most special stringcodes replaced
/// by the string parameters.
pub fn get_string<const N: usize>(string: StringID, args: [StringParameterData<'_>; N]) -> Vec<u8> {
    let mut params = args.map(StringParameter::from);
    get_string_with_params(string, &mut params)
}

/// The tagged descriptor of one parameter, borrowed for a synchronous call.
pub(crate) fn descriptor(parameter: StringParameterData<'_>) -> Descriptor {
    match parameter {
        StringParameterData::Empty => Descriptor {
            value: 0,
            bytes: std::ptr::null(),
            length: 0,
            r#type: 0,
            kind: 0,
        },
        StringParameterData::Integer(value) => Descriptor {
            value,
            bytes: std::ptr::null(),
            length: 0,
            r#type: 0,
            kind: 1,
        },
        StringParameterData::String(bytes) => Descriptor {
            value: 0,
            bytes: bytes.as_ptr(),
            length: bytes.len(),
            r#type: 0,
            kind: 2,
        },
    }
}

#[expect(
    unsafe_code,
    reason = "the sink reads the native string's bytes during its call"
)]
extern "C" fn append(target: *mut c_void, bytes: *const u8, length: usize) {
    // SAFETY: The callers of `sink_into` pass its target back with the native string's live bytes.
    unsafe {
        let target = &mut *target.cast::<Vec<u8>>();
        if length != 0 {
            target.extend_from_slice(std::slice::from_raw_parts(bytes, length));
        }
    }
}

/// Sink a native string into `target` (see [`crate::news_func::Sink`]).
pub(crate) fn sink_into(target: &mut Vec<u8>) -> (crate::news_func::Sink, *mut c_void) {
    (append, (&raw mut *target).cast())
}

#[cfg(test)]
mod tests {
    use super::make_string_id;
    use crate::strings_type::{StringID, StringIndexInTab, StringTab};

    /// `MakeStringID(TEXT_TAB_NEWGRF_START, index)` asserts `index < TAB_SIZE_NEWGRF` and returns
    /// `(64 << 11) + index` either way.
    #[test]
    fn make_string_id_asserts_the_newgrf_tab_size() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let last = make_string_id(
            StringTab::TEXT_TAB_NEWGRF_START,
            StringIndexInTab::from_base(524_287),
        );
        assert_eq!(
            (last, crate::services_assert::failure_count()),
            (StringID::from_base(655_359), 0)
        );
        let over = make_string_id(
            StringTab::TEXT_TAB_NEWGRF_START,
            StringIndexInTab::from_base(524_288),
        );
        assert_eq!(
            (over, crate::services_assert::failure_count()),
            (StringID::from_base(655_360), 1)
        );
    }

    /// Where the build asserts, an encoded string parameter reaches the native assertion via both
    /// `get_encoded_string` and `EncodedString::replace_param`.
    #[test]
    fn an_encoded_string_parameter_reaches_the_native_assertion() {
        use super::get_encoded_string;
        use crate::strings_type::StringParameterData;

        crate::services_assert::isolate_test!(isolate_test_record);
        let inner = get_encoded_string(StringID::from_base(1), &[]);
        let _ = get_encoded_string(
            StringID::from_base(2),
            &[StringParameterData::String(inner.as_bytes())],
        );
        assert_eq!(crate::services_assert::failure_count(), 1);

        let outer = get_encoded_string(StringID::from_base(2), &[StringParameterData::Integer(0)]);
        let _ = outer.replace_param(0, StringParameterData::String(inner.as_bytes()));
        assert_eq!(crate::services_assert::failure_count(), 2);
    }
}
