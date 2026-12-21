/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all sign related functions (`script/api/script_sign.cpp`), except
//! `ScriptSign::GetName`, which returns its native string to the VM.
//!
//! Signs stay in their native pool, read through the sign table ([`Signs`]) under its
//! contract. A wrapper that takes a name keeps a native holder for it and hands its input to
//! the body, which encodes and decodes it at the original's point; a fatal error of the
//! encoder reaches `ScriptObject::DoPlanned`, which throws it once no Rust frame is on the
//! stack.

use crate::company_type::Owner;
use crate::script_company::{self, CompanyID};
use crate::script_error::{
    enforce_deity_or_company_mode_valid, enforce_precondition, enforce_precondition_custom_error,
    enforce_precondition_encoded_text,
};
use crate::script_host::{self, Services};
use crate::script_object::{CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::services::ByteSpan;
use crate::signs_cmd::{CmdPlaceSign, CmdRenameSign, Services as Signs, load, utf8_string_length};
use crate::signs_type::{MAX_LENGTH_SIGN_NAME_CHARS, SignID};
use crate::tile_type::TileIndex;

/// `ScriptSign::IsValidSign`: checks whether the given sign index is valid, in the sign
/// table `t` the entry resolved.
pub(crate) fn is_valid_sign(s: &Services, t: &Signs, sign_id: SignID) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    let si = (t.sign)(sign_id);
    if si.is_null() {
        return false;
    }
    let owner = load((t.owner)(si));
    owner == script_host::get_company() || owner == Owner::OWNER_DEITY
}

/// `ScriptSign::GetOwner`: get the owner of a sign.
pub(crate) fn get_owner(s: &Services, sign_id: SignID) -> CompanyID {
    let t = script_host::signs(s);
    if !is_valid_sign(s, t, sign_id) {
        return CompanyID::COMPANY_INVALID;
    }

    script_company::to_script_company_id(load((t.owner)((t.sign)(sign_id))))
}

/// `name->GetDecodedText()` and its checks, shared by `SetName` and `BuildSign`: the
/// decoded text, or `None` when a check refused it.
fn decoded_name(t: &Signs, name: &TextInput) -> Result<Option<Vec<u8>>, FatalError> {
    if !enforce_precondition(!name.is_null()) {
        return Ok(None);
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_encoded_text(&text) {
        return Ok(None);
    }
    if !enforce_precondition_custom_error(
        utf8_string_length(t, ByteSpan::of(&text)) < MAX_LENGTH_SIGN_NAME_CHARS,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(None);
    }
    Ok(Some(text))
}

/// `ScriptSign::SetName`: set the name of a sign.
pub(crate) fn set_name(
    s: &Services,
    sign_id: SignID,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let t = script_host::signs(s);
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_sign(s, t, sign_id)) {
        return Ok(false);
    }
    let Some(text) = decoded_name(t, name)? else {
        return Ok(false);
    };

    plan.write(&CmdRenameSign {
        sign_id,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `ScriptSign::GetLocation`: gets the location of the sign.
pub(crate) fn get_location(s: &Services, sign_id: SignID) -> TileIndex {
    let t = script_host::signs(s);
    if !is_valid_sign(s, t, sign_id) {
        return TileIndex::INVALID_TILE;
    }

    let sign = (t.sign)(sign_id);
    let (x, y) = (load((t.x)(sign)), load((t.y)(sign)));
    script_host::world(s)
        .dimensions
        .tile_virt_xy(x.cast_unsigned(), y.cast_unsigned())
}

/// `ScriptSign::RemoveSign`: remove a sign.
pub(crate) fn remove_sign(s: &Services, sign_id: SignID, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_sign(s, script_host::signs(s), sign_id)) {
        return false;
    }
    plan.write(&CmdRenameSign {
        sign_id,
        text: b"" as &[u8],
    });
    true
}

/// `ScriptSign::BuildSign`: builds a sign on the map.
pub(crate) fn build_sign(
    s: &Services,
    location: TileIndex,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return Ok(false);
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(location)) {
        return Ok(false);
    }
    let Some(text) = decoded_name(script_host::signs(s), name)? else {
        return Ok(false);
    };

    plan.write_with_callback(&CmdPlaceSign {
        tile: location,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `ScriptSign::IsValidSign`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_sign_is_valid_sign(s: &Services, sign_id: SignID) -> u8 {
    u8::from(is_valid_sign(s, script_host::signs(s), sign_id))
}

/// `ScriptSign::GetOwner`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_sign_get_owner(s: &Services, sign_id: SignID) -> CompanyID {
    get_owner(s, sign_id)
}

/// `ScriptSign::SetName`.
///
/// # Safety
/// `name` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_sign_set_name(
    plan: &mut CommandPlan,
    s: &Services,
    sign_id: SignID,
    name: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_name(s, sign_id, unsafe { &*name }, plan);
    plan.status(result).base()
}

/// `ScriptSign::GetLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_sign_get_location(
    s: &Services,
    sign_id: SignID,
) -> TileIndex {
    get_location(s, sign_id)
}

/// `ScriptSign::RemoveSign`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_sign_remove_sign(
    plan: &mut CommandPlan,
    s: &Services,
    sign_id: SignID,
) -> u8 {
    u8::from(remove_sign(s, sign_id, plan))
}

/// `ScriptSign::BuildSign`.
///
/// # Safety
/// `name` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_sign_build_sign(
    plan: &mut CommandPlan,
    s: &Services,
    location: TileIndex,
    name: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = build_sign(s, location, unsafe { &*name }, plan);
    plan.status(result).base()
}
