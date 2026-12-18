/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act14.cpp`: `NewGRF` Action 0x14 handler.
//!
//! The loader runs Action 0x14 in `GLS_FILESCAN` under the game-state mutex, with
//! `_cur_gps.grfconfig` naming the live config of the file being scanned. `_cur_parameter`
//! names an element of that config's `param_info`, set after the vector last grows. The
//! handlers reach both through raw pointers, each access a field-sized load or store that ends
//! with its statement, and a list a text is added to is reached by its address, which stays in
//! place while the text is translated.
//!
//! A failed read returns `OTTDByteReaderSignal` through every level with the writes already
//! made. A handler's `false` ends `HandleNodes` at every level and is not an error.
use crate::debug::{Bytes, SignedHex, grf_msg};
use crate::game_state::GameState;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_config::{
    GRFConfig, GRFPalette, GRFParameterInfo, GRFParameterType, GRFParameterValueName,
    OptionalGRFParameterInfo,
};
use crate::newgrf_loading::{Services, cur_grfconfig};
use crate::newgrf_text::{add_grf_text_to_wrapper, add_translated_grf_text_to_list};
use crate::newgrf_text_type::{GRFTextList, GRFTextWrapper};
use std::ffi::c_char;
use std::ptr;

/// A handler's result: whether its node could be handled, or a failed read.
type Handled = Result<bool, OTTDByteReaderSignal>;

/// `DataHandler`: type of callback function for binary nodes.
type DataHandler = fn(usize, &mut ByteReader) -> Handled;
/// `TextHandler`: type of callback function for text nodes.
type TextHandler = fn(&Services, u8, &[u8]) -> bool;
/// `BranchHandler`: type of callback function for branch nodes.
type BranchHandler = fn(&Services, &mut ByteReader) -> Handled;

/// The handler of an [`AllowedSubtags`] node, the original's `std::variant`.
#[derive(Clone, Copy)]
enum Handler {
    /// A binary leaf node.
    Data(DataHandler),
    /// A text leaf node.
    Text(TextHandler),
    /// A branch node with a handler of its own.
    Branch(BranchHandler),
    /// A branch node whose subnodes are these tags.
    Span(&'static [AllowedSubtags]),
}

impl Handler {
    /// `type_visitor`: the type letter of the handler's kind.
    const fn type_letter(self) -> u8 {
        match self {
            Self::Data(_) => b'B',
            Self::Text(_) => b'T',
            Self::Branch(_) | Self::Span(_) => b'C',
        }
    }
}

/// `AllowedSubtags`: data structure to store the allowed id/type combinations for action 14.
/// The data can be represented as a tree with 3 types of nodes:
/// 1. Branch nodes (identified by 'C' for choice).
/// 2. Binary leaf nodes (identified by 'B').
/// 3. Text leaf nodes (identified by 'T').
struct AllowedSubtags {
    /// The identifier for this node.
    id: u32,
    /// The handler for this node.
    handler: Handler,
}

/// A multi-character literal such as `'NAME'`: its characters, the first the most significant.
const fn tag(id: [u8; 4]) -> u32 {
    u32::from_be_bytes(id)
}

/// `_cur_parameter`: the parameter which info is currently changed by the newgrf.
static CUR_PARAMETER: GameState<*mut GRFParameterInfo> = GameState::new(ptr::null_mut());

/// `_cur_parameter`.
#[expect(unsafe_code, reason = "the handler's static (the module's contract)")]
fn cur_parameter() -> *mut GRFParameterInfo {
    // SAFETY: The module's contract.
    unsafe { *CUR_PARAMETER.get() }
}

/// `_cur_gps.grfconfig->ident.grfid`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn cur_grfid() -> u32 {
    // SAFETY: The module's contract.
    unsafe { (*cur_grfconfig()).ident.grfid }
}

/// `AddGRFTextToList(_cur_gps.grfconfig->FIELD, langid, grfid, allow_newlines, str)` for one
/// of the config's three texts.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn add_config_text(
    s: &Services,
    field: fn(*mut GRFConfig) -> *mut GRFTextWrapper,
    langid: u8,
    allow_newlines: bool,
    str: &[u8],
) {
    let config = cur_grfconfig();
    // SAFETY: The module's contract.
    let grfid = unsafe { (*config).ident.grfid };
    add_grf_text_to_wrapper(s.text(), field(config), langid, grfid, allow_newlines, str);
}

/// The address of a live config's `name`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn name_of(config: *mut GRFConfig) -> *mut GRFTextWrapper {
    // SAFETY: The module's contract: the address only.
    unsafe { &raw mut (*config).name }
}
/// The address of a live config's `info`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn info_of(config: *mut GRFConfig) -> *mut GRFTextWrapper {
    // SAFETY: The module's contract: the address only.
    unsafe { &raw mut (*config).info }
}
/// The address of a live config's `url`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn url_of(config: *mut GRFConfig) -> *mut GRFTextWrapper {
    // SAFETY: The module's contract: the address only.
    unsafe { &raw mut (*config).url }
}

/// Callback function for 'INFO'->'NAME' to add a translation to the newgrf name.
fn change_grf_name(s: &Services, langid: u8, str: &[u8]) -> bool {
    add_config_text(s, name_of, langid, false, str);
    true
}

/// Callback function for 'INFO'->'DESC' to add a translation to the newgrf description.
fn change_grf_description(s: &Services, langid: u8, str: &[u8]) -> bool {
    add_config_text(s, info_of, langid, true, str);
    true
}

/// Callback function for 'INFO'->'URL_' to set the newgrf url.
fn change_grf_url(s: &Services, langid: u8, str: &[u8]) -> bool {
    add_config_text(s, url_of, langid, false, str);
    true
}

/// Callback function for 'INFO'->'NPAR' to set the number of valid parameters.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn change_grf_num_used_params(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 1 {
        let value = buf.read_byte()?.min(GRFConfig::MAX_NUM_PARAMS);
        // SAFETY: The module's contract.
        unsafe { (*cur_grfconfig()).num_valid_params = value };
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected only 1 byte for 'INFO'->'NPAR' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// The `char` a handler reads its byte into, printed by `{:02X}` as a signed or unsigned
/// integer as the platform's `char` is.
fn char_value(data: u8) -> SignedHex {
    SignedHex(i32::from(c_char::from_ne_bytes([data])))
}

/// Callback function for 'INFO'->'PALS' to set the number of valid parameters.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn change_grf_palette(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 1 {
        let data = buf.read_byte()?;
        let pal = match data {
            b'*' | b'A' => GRFPalette::GRFP_GRF_ANY,
            b'W' => GRFPalette::GRFP_GRF_WINDOWS,
            b'D' => GRFPalette::GRFP_GRF_DOS,
            _ => {
                grf_msg!(
                    2,
                    "StaticGRFInfo: unexpected value '{:02X}' for 'INFO'->'PALS', ignoring this field",
                    char_value(data)
                );
                GRFPalette::GRFP_GRF_UNSET
            }
        };
        if pal != GRFPalette::GRFP_GRF_UNSET {
            // SAFETY: The module's contract; each access ends with its statement.
            unsafe {
                (*cur_grfconfig()).palette &= !GRFPalette::GRFP_GRF_MASK.to_underlying();
                (*cur_grfconfig()).palette |= pal.to_underlying();
            }
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected only 1 byte for 'INFO'->'PALS' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// Callback function for 'INFO'->'BLTR' to set the blitter info.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn change_grf_blitter(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 1 {
        let data = buf.read_byte()?;
        let pal = match data {
            b'8' => GRFPalette::GRFP_BLT_UNSET,
            b'3' => GRFPalette::GRFP_BLT_32BPP,
            _ => {
                grf_msg!(
                    2,
                    "StaticGRFInfo: unexpected value '{:02X}' for 'INFO'->'BLTR', ignoring this field",
                    char_value(data)
                );
                return Ok(true);
            }
        };
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe {
            (*cur_grfconfig()).palette &= !GRFPalette::GRFP_BLT_MASK.to_underlying();
            (*cur_grfconfig()).palette |= pal.to_underlying();
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected only 1 byte for 'INFO'->'BLTR' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// Callback function for 'INFO'->'VRSN' to the version of the `NewGRF`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn change_grf_version(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 4 {
        // Set min_loadable_version as well (default to minimal compatibility)
        let version = buf.read_dword()?;
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe {
            (*cur_grfconfig()).min_loadable_version = version;
            (*cur_grfconfig()).version = version;
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 4 bytes for 'INFO'->'VRSN' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// Callback function for 'INFO'->'MINV' to the minimum compatible version of the `NewGRF`.
#[expect(unsafe_code, reason = "the scanned config (the module's contract)")]
fn change_grf_min_version(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 4 {
        let config = cur_grfconfig();
        let min_version = buf.read_dword()?;
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe { (*config).min_loadable_version = min_version };
        // SAFETY: The module's contract; the access ends with its statement.
        if unsafe { (*config).version } == 0 {
            grf_msg!(
                2,
                "StaticGRFInfo: 'MINV' defined before 'VRSN' or 'VRSN' set to 0, ignoring this field"
            );
            // SAFETY: The module's contract; the access ends with its statement.
            unsafe { (*config).min_loadable_version = 0 };
        }
        // SAFETY: The module's contract; the access ends with its statement.
        if unsafe { (*config).version < (*config).min_loadable_version } {
            grf_msg!(
                2,
                "StaticGRFInfo: 'MINV' defined as {}, limiting it to 'VRSN'",
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*config).min_loadable_version }
            );
            // SAFETY: The module's contract; the access ends with its statement.
            unsafe { (*config).min_loadable_version = (*config).version };
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 4 bytes for 'INFO'->'MINV' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// `AddGRFTextToList(_cur_parameter->FIELD, langid, grfid, allow_newlines, str)` for the
/// parameter's name or description.
#[expect(unsafe_code, reason = "the current parameter (the module's contract)")]
fn add_parameter_text(s: &Services, desc: bool, langid: u8, str: &[u8]) {
    let grfid = cur_grfid();
    let parameter = cur_parameter();
    // SAFETY: The module's contract: the address only.
    let list: *mut GRFTextList = unsafe {
        if desc {
            &raw mut (*parameter).desc
        } else {
            &raw mut (*parameter).name
        }
    };
    add_translated_grf_text_to_list(s.text(), list, langid, grfid, desc, str);
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'NAME' to set the name of a parameter.
fn change_grf_param_name(s: &Services, langid: u8, str: &[u8]) -> bool {
    add_parameter_text(s, false, langid, str);
    true
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'DESC' to set the description of a
/// parameter.
fn change_grf_param_description(s: &Services, langid: u8, str: &[u8]) -> bool {
    add_parameter_text(s, true, langid, str);
    true
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'TYPE' to set the typeof a parameter.
#[expect(unsafe_code, reason = "the current parameter (the module's contract)")]
fn change_grf_param_type(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 1 {
        let r#type = GRFParameterType::from_underlying(buf.read_byte()?);
        if r#type < GRFParameterType::PTYPE_END {
            // SAFETY: The module's contract.
            unsafe { (*cur_parameter()).r#type = r#type };
        } else {
            grf_msg!(
                3,
                "StaticGRFInfo: unknown parameter type {}, ignoring this field",
                r#type.to_underlying()
            );
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 1 byte for 'INFO'->'PARA'->'TYPE' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    Ok(true)
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'LIMI' to set the min/max value of a
/// parameter.
#[expect(unsafe_code, reason = "the current parameter (the module's contract)")]
fn change_grf_param_limits(len: usize, buf: &mut ByteReader) -> Handled {
    // SAFETY: The module's contract; each access ends with its statement.
    if unsafe { (*cur_parameter()).r#type } != GRFParameterType::PTYPE_UINT_ENUM {
        grf_msg!(
            2,
            "StaticGRFInfo: 'INFO'->'PARA'->'LIMI' is only valid for parameters with type uint/enum, ignoring this field"
        );
        buf.skip(len)?;
    } else if len != 8 {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 8 bytes for 'INFO'->'PARA'->'LIMI' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    } else {
        let min_value = buf.read_dword()?;
        let max_value = buf.read_dword()?;
        if min_value <= max_value {
            // SAFETY: The module's contract; the access ends with its statement.
            unsafe {
                (*cur_parameter()).min_value = min_value;
                (*cur_parameter()).max_value = max_value;
            }
        } else {
            grf_msg!(
                2,
                "StaticGRFInfo: 'INFO'->'PARA'->'LIMI' values are incoherent, ignoring this field"
            );
        }
    }
    Ok(true)
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'MASK' to set the parameter and bits to
/// use.
#[expect(unsafe_code, reason = "the current parameter (the module's contract)")]
fn change_grf_param_mask(len: usize, buf: &mut ByteReader) -> Handled {
    if (1..=3).contains(&len) {
        let param_nr = buf.read_byte()?;
        if param_nr >= GRFConfig::MAX_NUM_PARAMS {
            grf_msg!(
                2,
                "StaticGRFInfo: invalid parameter number in 'INFO'->'PARA'->'MASK', param {}, ignoring this field",
                param_nr
            );
            buf.skip(len - 1)?;
        } else {
            let parameter = cur_parameter();
            // SAFETY: The module's contract; each access ends with its statement.
            unsafe { (*parameter).param_nr = param_nr };
            if len >= 2 {
                let first_bit = buf.read_byte()?.min(31);
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*parameter).first_bit = first_bit };
            }
            if len >= 3 {
                let num_bit = buf.read_byte()?;
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*parameter).num_bit = num_bit.min(32 - (*parameter).first_bit) };
            }
        }
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 1 to 3 bytes for 'INFO'->'PARA'->'MASK' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }

    Ok(true)
}

/// Callback function for 'INFO'->'PARAM'->`param_num`->'DFLT' to set the default value.
#[expect(
    unsafe_code,
    reason = "the scanned config and its current parameter (the module's contract)"
)]
fn change_grf_param_default(len: usize, buf: &mut ByteReader) -> Handled {
    if len == 4 {
        let def_value = buf.read_dword()?;
        // SAFETY: The module's contract.
        unsafe { (*cur_parameter()).def_value = def_value };
    } else {
        grf_msg!(
            2,
            "StaticGRFInfo: expected 4 bytes for 'INFO'->'PARA'->'DEFA' but got {}, ignoring this field",
            len
        );
        buf.skip(len)?;
    }
    // SAFETY: As above.
    unsafe { (*cur_grfconfig()).has_param_defaults = true };
    Ok(true)
}

/// Callback function for 'INFO'->'PARA'->`param_num`->'VALU' to set the names of some parameter
/// values (type uint/enum) or the names of some bits (type bitmask). In both cases the format is
/// the same: each subnode should be a text node with the value/bit number as id.
#[expect(unsafe_code, reason = "the current parameter (the module's contract)")]
fn change_grf_param_value_names(s: &Services, buf: &mut ByteReader) -> Handled {
    let mut r#type = buf.read_byte()?;
    while r#type != 0 {
        let id = buf.read_dword()?;
        // SAFETY: The module's contract; the access ends with its statement.
        if r#type != b'T' || id > unsafe { (*cur_parameter()).max_value } {
            grf_msg!(
                2,
                "StaticGRFInfo: all child nodes of 'INFO'->'PARA'->param_num->'VALU' should have type 't' and the value/bit number as id"
            );
            if !skip_unknown_info(buf, r#type)? {
                return Ok(false);
            }
            r#type = buf.read_byte()?;
            continue;
        }

        let langid = buf.read_byte()?;
        let name_string = buf.read_string_bytes();

        // The names stay sorted by value: a lower-bound search, and an insert where the value
        // is missing.
        // SAFETY: As above; the borrow ends with the block, which makes no call.
        let list: *mut GRFTextList = unsafe {
            let value_names = &mut (*cur_parameter()).value_names;
            let it = value_names.partition_point(|name| name.first < id);
            if it == value_names.len() || value_names[it].first != id {
                value_names.insert(
                    it,
                    GRFParameterValueName {
                        first: id,
                        second: GRFTextList::new(),
                    },
                );
            }
            &raw mut (*value_names.as_mut_ptr().add(it)).second
        };
        add_translated_grf_text_to_list(s.text(), list, langid, cur_grfid(), false, name_string);

        r#type = buf.read_byte()?;
    }
    Ok(true)
}

/// Action14 parameter tags
static TAGS_PARAMETERS: [AllowedSubtags; 7] = [
    AllowedSubtags {
        id: tag(*b"NAME"),
        handler: Handler::Text(change_grf_param_name),
    },
    AllowedSubtags {
        id: tag(*b"DESC"),
        handler: Handler::Text(change_grf_param_description),
    },
    AllowedSubtags {
        id: tag(*b"TYPE"),
        handler: Handler::Data(change_grf_param_type),
    },
    AllowedSubtags {
        id: tag(*b"LIMI"),
        handler: Handler::Data(change_grf_param_limits),
    },
    AllowedSubtags {
        id: tag(*b"MASK"),
        handler: Handler::Data(change_grf_param_mask),
    },
    AllowedSubtags {
        id: tag(*b"VALU"),
        handler: Handler::Branch(change_grf_param_value_names),
    },
    AllowedSubtags {
        id: tag(*b"DFLT"),
        handler: Handler::Data(change_grf_param_default),
    },
];

/// Callback function for 'INFO'->'PARA' to set extra information about the parameters. Each
/// subnode of 'INFO'->'PARA' should be a branch node with the parameter number as id. The
/// first parameter has id 0. The maximum parameter that can be changed is set by
/// 'INFO'->'NPAR' which defaults to 80.
#[expect(
    unsafe_code,
    reason = "the scanned config and the handler's static (the module's contract)"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GRFParameterInfo(uint nr)'s uint8_t param_nr(nr) (newgrf_config.h)"
)]
fn handle_parameter_info(s: &Services, buf: &mut ByteReader) -> Handled {
    let mut r#type = buf.read_byte()?;
    while r#type != 0 {
        let id = buf.read_dword()?;
        let config = cur_grfconfig();
        // SAFETY: The module's contract; the access ends with its statement.
        if r#type != b'C' || id >= u32::from(unsafe { (*config).num_valid_params }) {
            grf_msg!(
                2,
                "StaticGRFInfo: all child nodes of 'INFO'->'PARA' should have type 'C' and their parameter number as id"
            );
            if !skip_unknown_info(buf, r#type)? {
                return Ok(false);
            }
            r#type = buf.read_byte()?;
            continue;
        }

        let index = id as usize;
        // SAFETY: As above; the borrow ends with the block, which makes no call, and the
        // vector does not grow again before the parameter's nodes are handled.
        let cur = unsafe {
            let param_info = &mut (*config).param_info;
            if index >= param_info.len() {
                param_info.resize_with(index + 1, OptionalGRFParameterInfo::none);
            }
            if !param_info[index].has_value {
                param_info[index] = OptionalGRFParameterInfo {
                    has_value: true,
                    value: GRFParameterInfo::new(id as u8),
                };
            }
            &raw mut (*param_info.as_mut_ptr().add(index)).value
        };
        // SAFETY: The module's static, written under the game-state mutex.
        unsafe { *CUR_PARAMETER.get() = cur };
        // Read all parameter-data and process each node.
        if !handle_nodes(s, buf, &TAGS_PARAMETERS)? {
            return Ok(false);
        }
        r#type = buf.read_byte()?;
    }
    Ok(true)
}

/// Action14 tags for the INFO node
static TAGS_INFO: [AllowedSubtags; 9] = [
    AllowedSubtags {
        id: tag(*b"NAME"),
        handler: Handler::Text(change_grf_name),
    },
    AllowedSubtags {
        id: tag(*b"DESC"),
        handler: Handler::Text(change_grf_description),
    },
    AllowedSubtags {
        id: tag(*b"URL_"),
        handler: Handler::Text(change_grf_url),
    },
    AllowedSubtags {
        id: tag(*b"NPAR"),
        handler: Handler::Data(change_grf_num_used_params),
    },
    AllowedSubtags {
        id: tag(*b"PALS"),
        handler: Handler::Data(change_grf_palette),
    },
    AllowedSubtags {
        id: tag(*b"BLTR"),
        handler: Handler::Data(change_grf_blitter),
    },
    AllowedSubtags {
        id: tag(*b"VRSN"),
        handler: Handler::Data(change_grf_version),
    },
    AllowedSubtags {
        id: tag(*b"MINV"),
        handler: Handler::Data(change_grf_min_version),
    },
    AllowedSubtags {
        id: tag(*b"PARA"),
        handler: Handler::Branch(handle_parameter_info),
    },
];

/// Action14 root tags
static TAGS_ROOT: [AllowedSubtags; 1] = [AllowedSubtags {
    id: tag(*b"INFO"),
    handler: Handler::Span(&TAGS_INFO),
}];

/// `SkipUnknownInfo`: try to skip the current node of `type` and all subnodes (if it's a branch
/// node). Returns true if we could skip the node, false if an error occurred.
fn skip_unknown_info(buf: &mut ByteReader, r#type: u8) -> Handled {
    // type and id are already read
    match r#type {
        b'C' => {
            let mut new_type = buf.read_byte()?;
            while new_type != 0 {
                buf.read_dword()?; // skip the id
                if !skip_unknown_info(buf, new_type)? {
                    return Ok(false);
                }
                new_type = buf.read_byte()?;
            }
        }

        b'T' => {
            buf.read_byte()?; // lang
            buf.read_string(); // actual text
        }

        b'B' => {
            let size = buf.read_word()?;
            buf.skip(usize::from(size))?;
        }

        _ => return Ok(false),
    }

    Ok(true)
}

/// `HandleNode`: handle the node of `type` and `id` of an Action14 with its allowed `subtags`.
/// Returns whether all tags could be handled.
fn handle_node(
    s: &Services,
    r#type: u8,
    id: u32,
    buf: &mut ByteReader,
    subtags: &[AllowedSubtags],
) -> Handled {
    for tag in subtags {
        // Visitor to get a subtag handler's type.
        if tag.id != id.swap_bytes() || tag.handler.type_letter() != r#type {
            continue;
        }
        // Visitor to evaluate a subtag handler.
        return match tag.handler {
            Handler::Data(handler) => {
                let len = usize::from(buf.read_word()?);
                if buf.remaining() < len {
                    return Ok(false);
                }
                handler(len, buf)
            }
            Handler::Text(handler) => {
                let langid = buf.read_byte()?;
                Ok(handler(s, langid, buf.read_string_bytes()))
            }
            Handler::Branch(handler) => handler(s, buf),
            Handler::Span(subtags) => handle_nodes(s, buf, subtags),
        };
    }

    grf_msg!(
        2,
        "StaticGRFInfo: unknown type/id combination found, type={}, id={:x}",
        Bytes(&[r#type]),
        id
    );
    skip_unknown_info(buf, r#type)
}

/// `HandleNodes`: handle the contents of a 'C' choice of an Action14 with its `subtags`.
/// Returns whether the nodes could all be handled.
fn handle_nodes(s: &Services, buf: &mut ByteReader, subtags: &[AllowedSubtags]) -> Handled {
    let mut r#type = buf.read_byte()?;
    while r#type != 0 {
        let id = buf.read_dword()?;
        if !handle_node(s, r#type, id, buf, subtags)? {
            return Ok(false);
        }
        r#type = buf.read_byte()?;
    }
    Ok(true)
}

/// `StaticGRFInfo`: handle Action 0x14.
pub(crate) fn static_grf_info(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <14> <type> <id> <text/data...>
    handle_nodes(s, buf, &TAGS_ROOT)?;
    Ok(())
}
