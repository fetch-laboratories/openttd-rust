/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `strings_sl.cpp`: code handling saving and loading of strings: the old string IDs, the
//! old custom names and the `NAME` chunk that holds them.
//!
//! `_old_name_array` is a process-wide static, present from `InitializeOldNames` until
//! `ResetOldNames`. Loading, the old loader and the conversions after loading are
//! serialized by the game-state mutex; each access takes the one borrow of the array and
//! ends it before it calls the codec.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, copy_bytes, corrupt,
    get_field_length, iterate_array, version_before,
};
use crate::bitmath_func::gb;
use crate::game_state::GameState;
use crate::math::is_inside_mm;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_func::get_string_tab;
use crate::strings_type::{SPECSTR_COMPANY_NAME_START, StringID, StringTab};
use crate::table::strings::{
    STR_SV_AIRCRAFT_NAME, STR_SV_EMPTY, STR_SV_ROAD_VEHICLE_NAME, STR_SV_SHIP_NAME, STR_SV_STNAME,
    STR_SV_TRAIN_NAME, STR_SV_UNNAMED,
};
use std::ffi::c_void;

/// The number of custom strings stored in old savegames.
const NUM_OLD_STRINGS: usize = 512;
/// The number of characters per string.
const LEN_OLD_STRINGS: usize = 32;

/// `RemapOldStringID`: remap a string ID from the old format to the new format.
pub(crate) fn remap_old_string_id(s: StringID) -> StringID {
    match s.base() {
        0x0006 => STR_SV_EMPTY,
        0x7000 => STR_SV_UNNAMED,
        0x70E4 | 0x70E9 => SPECSTR_COMPANY_NAME_START,
        0x8864 => STR_SV_TRAIN_NAME,
        0x902B => STR_SV_ROAD_VEHICLE_NAME,
        0x9830 => STR_SV_SHIP_NAME,
        0xA02F => STR_SV_AIRCRAFT_NAME,

        base => {
            if is_inside_mm(base as usize, 0x300F, 0x3030) {
                StringID::from_base(base - 0x300F + STR_SV_STNAME.base())
            } else {
                s
            }
        }
    }
}

/// Location to load the old names to.
static OLD_NAME_ARRAY: GameState<Option<Box<[Vec<u8>]>>> = GameState::new(None);

/// Run `f` on the `_old_name_array` slot. The borrow ends before `f` returns; `f` calls no
/// codec or native code.
#[allow(
    unsafe_code,
    reason = "the one borrow of the process-wide array, under the module's contract"
)]
fn with_old_name_array<R>(f: impl FnOnce(&mut Option<Box<[Vec<u8>]>>) -> R) -> R {
    // SAFETY: The module's contract.
    f(unsafe { &mut *OLD_NAME_ARRAY.get() })
}

/// Run `f` on `_old_name_array`, which `InitializeOldNames` has made.
fn with_old_names<R>(f: impl FnOnce(&mut [Vec<u8>]) -> R) -> R {
    with_old_name_array(|array| {
        f(array
            .as_deref_mut()
            .expect("`_old_name_array` is made before old names are read"))
    })
}

/// `CopyFromOldName`: copy and convert old custom names to UTF-8. They were all stored in a
/// 512 by 32 (200 by 24 for TTO) long string array and are now stored with stations,
/// waypoints and other places with names. Returns the clone of the custom name `id`.
pub(crate) fn copy_from_old_name(id: StringID) -> Vec<u8> {
    /* Is this name an (old) custom name? */
    if get_string_tab(id) != StringTab::TEXT_TAB_OLD_CUSTOM {
        return Vec::new();
    }

    let index = gb(id.base(), 0, 9) as usize;
    if version_before(SaveLoadVersion::SLV_37) {
        with_old_names(|names| {
            let mut result = Vec::new();
            for &s in &names[index] {
                if s == 0 {
                    break;
                }
                let mut c = u32::from(s); // cast to unsigned before integer promotion

                /* Map from non-ISO8859-15 characters to UTF-8. */
                c = match c {
                    0xA4 => 0x20AC, // Euro
                    0xA6 => 0x0160, // S with caron
                    0xA8 => 0x0161, // s with caron
                    0xB4 => 0x017D, // Z with caron
                    0xB8 => 0x017E, // z with caron
                    0xBC => 0x0152, // OE ligature
                    0xBD => 0x0153, // oe ligature
                    0xBE => 0x0178, // Y with diaeresis
                    _ => c,
                };

                if crate::string_func::is_printable(c) {
                    let encoded = crate::utf8::encode(c);
                    result.extend_from_slice(&encoded.bytes[..encoded.length]);
                }
            }
            result
        })
    } else {
        /* Name will already be in UTF-8. */
        with_old_names(|names| {
            crate::string_validation::make_valid(
                &names[index],
                StringValidationSettings::from_element(
                    StringValidationSetting::ReplaceWithQuestionMark,
                ),
            )
        })
    }
}

/// `ResetOldNames`: free the memory of the old names array. Should be called once the old
/// names have all been converted.
pub(crate) fn reset_old_names() {
    with_old_name_array(|array| *array = None);
}

/// `InitializeOldNames`: initialize the old names table memory.
pub(crate) fn initialize_old_names() {
    // 200 would be enough for TTO savegames
    with_old_name_array(|array| {
        *array = Some(vec![Vec::new(); NUM_OLD_STRINGS].into_boxed_slice());
    });
}

/// The `NAME` chunk.
pub(super) struct NameChunkHandler;

/// The chunk of the old custom names.
pub(super) static NAME: NameChunkHandler = NameChunkHandler;

impl RustChunkHandler for NameChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"NAME")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                return Ok(());
            }
            if index as usize >= NUM_OLD_STRINGS {
                return Err(corrupt("Invalid old name index"));
            }
            let length = get_field_length();
            if length > LEN_OLD_STRINGS {
                return Err(corrupt("Invalid old name length"));
            }

            // `SlReadString`: the cell is resized before it is read, and keeps what was read
            // when the read fails.
            let mut cell = with_old_names(|names| std::mem::take(&mut names[index as usize]));
            cell.resize(length, 0);
            let result = copy_bytes(services, cell.as_mut_ptr(), length);
            with_old_names(|names| names[index as usize] = cell);
            result?;
        }
    }
}

/* Facades for the native callers. */

/// `RemapOldStringID`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_string_remap(s: u32) -> u32 {
    remap_old_string_id(StringID::from_base(s)).base()
}

/// `CopyFromOldName`: `assign(result, data, length)` stores the clone of the custom name
/// `id` into the caller's `std::string` at `result`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_name_copy(
    id: u32,
    result: *mut c_void,
    assign: extern "C" fn(result: *mut c_void, data: *const u8, length: usize),
) {
    let name = copy_from_old_name(StringID::from_base(id));
    assign(result, name.as_ptr(), name.len());
}

/// `InitializeOldNames`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_names_initialize() {
    initialize_old_names();
}

/// `ResetOldNames`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_names_reset() {
    reset_old_names();
}

/// `_old_name_array[index] = std::string(data, length)`, of the old loader's
/// `LoadOldCustomString`. Data is stored in fixed size "cells", read completely; validation
/// and conversion to UTF-8 are happening at a later stage.
///
/// # Safety
/// `data` holds `length` readable bytes.
#[allow(unsafe_code, reason = "a C ABI export and the caller's bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_old_name_store(index: usize, data: *const u8, length: usize) {
    // SAFETY: The caller's contract.
    let bytes = unsafe { std::slice::from_raw_parts(data, length) }.to_vec();
    with_old_names(|names| names[index] = bytes);
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_ARRAY, TestCodec, array};
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{NAME, copy_from_old_name, initialize_old_names, reset_old_names, with_old_names};
    use crate::strings_type::StringID;

    /// The `StringID` of the old custom name `index`.
    fn old_name(index: u32) -> StringID {
        StringID::from_base((15 << 11) | index)
    }

    /// The old name chunk rejects an index past the 512 names and a name longer than 32
    /// bytes, and a name cut short keeps the cell resized to its length with the bytes read.
    #[test]
    fn old_names_are_bounded_and_resized_before_reading() {
        let codec = TestCodec::new(SaveLoadVersion(36));
        initialize_old_names();

        // 512 empty rows give indices 0 to 511; the next row has index 512.
        let mut bytes = vec![CH_ARRAY];
        bytes.extend([1; 512]);
        bytes.extend([2, b'x', 0]);
        let loaded = codec.load(&NAME, &bytes);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Invalid old name index");

        let loaded = codec.load(&NAME, &array(CH_ARRAY, None, &[&[b'y'; 33]]));
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Invalid old name length");

        let loaded = codec.load(&NAME, &[CH_ARRAY, 1, 11, b'a', b'b', b'c', b'd']);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Unexpected end of chunk");
        assert_eq!(
            with_old_names(|names| names[1].clone()),
            b"abcd\0\0\0\0\0\0"
        );

        reset_old_names();
    }

    /// Before `SLV_37` a name stops at its NUL, maps the eight characters ISO 8859-15
    /// moved to their Unicode code points, and drops unprintable characters; from `SLV_37`
    /// it is UTF-8 made valid, with invalid bytes skipped and unprintable characters
    /// replaced. Other string IDs give an empty name.
    #[test]
    fn old_names_are_converted_by_version() {
        let codec = TestCodec::new(SaveLoadVersion(36));
        initialize_old_names();
        let cell = [
            b'A', 0xA4, 0xA6, 0xA8, 0xB4, 0xB8, 0xBC, 0xBD, 0xBE, 0x01, 0xE9, 0, b'Z',
        ];
        let loaded = codec.load(&NAME, &array(CH_ARRAY, None, &[&[], &[], &cell]));
        assert_eq!(loaded.status, Ok(()));

        let expected: String = [
            'A', '\u{20AC}', '\u{160}', '\u{161}', '\u{17D}', '\u{17E}', '\u{152}', '\u{153}',
            '\u{178}', '\u{E9}',
        ]
        .into_iter()
        .collect();
        assert_eq!(copy_from_old_name(old_name(2)), expected.as_bytes());
        assert_eq!(copy_from_old_name(StringID::from_base(2)), b"");
        drop(codec);

        let _codec = TestCodec::new(SaveLoadVersion(37));
        // An invalid byte is skipped and an unprintable character replaced.
        with_old_names(|names| names[3] = vec![b'a', 0xFF, 0x01, b'b']);
        assert_eq!(copy_from_old_name(old_name(3)), b"a?b");
        reset_old_names();
    }
}

#[cfg(test)]
mod conversion_tests {
    use super::super::test_codec::TestCodec;
    use super::super::{OpenTTDSaveLoadServices, SaveLoadVersion, VarType, VarTypes, write_value};
    use super::{initialize_old_names, reset_old_names, with_old_names};
    use std::ffi::c_void;

    /// `std::string::resize` over a `Vec<u8>` the test owns.
    #[allow(unsafe_code, reason = "the test's string and the codec's output slot")]
    extern "C" fn resize(ptr: *mut c_void, length: usize, data: *mut *mut u8) -> bool {
        // SAFETY: The test passes its `Vec<u8>` and the codec its output slot.
        unsafe {
            let string = &mut *ptr.cast::<Vec<u8>>();
            string.resize(length, 0);
            *data = string.as_mut_ptr();
        }
        true
    }

    /// An `SLE_VAR_NAME` value is a custom name's string ID: the codec converts the name it
    /// names and stores it into the native string, resized to the converted length.
    #[test]
    fn old_name_value_is_copied_into_the_string() {
        let codec = TestCodec::new(SaveLoadVersion(36));
        initialize_old_names();
        with_old_names(|names| names[5] = vec![b'N', 0xA4, b'1', 0]);
        let services = OpenTTDSaveLoadServices {
            string_resize: resize,
            ..codec.services()
        };
        let mut string = b"previous".to_vec();
        let id = (15 << 11) | 5;
        assert_eq!(
            write_value(
                &services,
                (&raw mut string).cast(),
                VarType::from(VarTypes::SLE_VAR_NAME),
                i64::from(id),
            ),
            Ok(())
        );
        assert_eq!(string, "N\u{20AC}1".as_bytes());
        reset_old_names();
    }
}
