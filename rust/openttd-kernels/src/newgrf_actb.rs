/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_actb.cpp`: `NewGRF` Action 0x0B handler.
//!
//! # Contract
//!
//! The loader runs Action 0x0B under the game-state mutex, with `_cur_gps` naming a live file
//! and config. The error this body finds or adds in the config's `errors` is live until that
//! vector next changes, which no call of this body makes after it takes the error. Each access to `_cur_gps` is
//! a field-sized load that ends with its statement.
use crate::bitmath_func::{clr_bit8, has_bit};
use crate::control_codes::StringControlCode;
use crate::debug::grf_msg;
use crate::industrytype::NativeVec;
use crate::newgrf::GrfLoadingStage;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_loading::{Services, cur_gps, cur_grffile, disable_grf};
use crate::newgrf_text::{check_grf_lang_id, translate_ttdpatch_codes};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_NEWGRF_ERROR_DOS_OR_WINDOWS, STR_NEWGRF_ERROR_INVALID_PARAMETER,
    STR_NEWGRF_ERROR_LOAD_AFTER, STR_NEWGRF_ERROR_LOAD_BEFORE, STR_NEWGRF_ERROR_MSG_ERROR,
    STR_NEWGRF_ERROR_MSG_FATAL, STR_NEWGRF_ERROR_MSG_INFO, STR_NEWGRF_ERROR_MSG_WARNING,
    STR_NEWGRF_ERROR_OTTD_VERSION_NUMBER, STR_NEWGRF_ERROR_UNSET_SWITCH,
    STR_NEWGRF_ERROR_VERSION_NUMBER, STR_NULL,
};

/// `msgstr`: the built-in messages.
const MSGSTR: [StringID; 7] = [
    STR_NEWGRF_ERROR_VERSION_NUMBER,
    STR_NEWGRF_ERROR_DOS_OR_WINDOWS,
    STR_NEWGRF_ERROR_UNSET_SWITCH,
    STR_NEWGRF_ERROR_INVALID_PARAMETER,
    STR_NEWGRF_ERROR_LOAD_BEFORE,
    STR_NEWGRF_ERROR_LOAD_AFTER,
    STR_NEWGRF_ERROR_OTTD_VERSION_NUMBER,
];

/// `sevstr`: the severities.
const SEVSTR: [StringID; 4] = [
    STR_NEWGRF_ERROR_MSG_INFO,
    STR_NEWGRF_ERROR_MSG_WARNING,
    STR_NEWGRF_ERROR_MSG_ERROR,
    STR_NEWGRF_ERROR_MSG_FATAL,
];

/// `GRFLoadError`: Action 0x0B.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the read string's bytes (the module's contract)"
)]
pub(crate) fn grf_load_error(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <0B> <severity> <language-id> <message-id> [<message...> 00] [<data...>] 00 [<parnum>]
    //
    // B severity      00: notice, continue loading grf file
    //                 01: warning, continue loading grf file
    //                 02: error, but continue loading grf file, and attempt
    //                     loading grf again when loading or starting next game
    //                 03: error, abort loading and prevent loading again in
    //                     the future (only when restarting the patch)
    // B language-id   see action 4, use 1F for built-in error messages
    // B message-id    message to show, see below
    // S message       for custom messages (message-id FF), text of the message
    //                 not present for built-in messages.
    // V data          additional data for built-in (or custom) messages
    // B parnum        parameter numbers to be shown in the message (maximum of 2)

    let mut severity = buf.read_byte()?;
    let lang = buf.read_byte()?;
    let message_id = buf.read_byte()?;

    // The current file, which no call of this body replaces.
    let grffile = cur_grffile(s);

    // Skip the error if it isn't valid for the current language.
    if !check_grf_lang_id(lang, grffile.grf_version()) {
        return Ok(());
    }

    let gps = cur_gps();
    // Skip the error until the activation stage unless bit 7 of the severity is set.
    // SAFETY: The module's contract; each access ends with its statement.
    let stage = unsafe { (*gps).stage };
    if !has_bit(severity, 7) && stage == GrfLoadingStage::GLS_INIT {
        grf_msg!(
            7,
            "GRFLoadError: Skipping non-fatal GRFLoadError in stage {}",
            stage.to_underlying()
        );
        return Ok(());
    }
    clr_bit8(&mut severity, 7);

    if usize::from(severity) >= SEVSTR.len() {
        grf_msg!(
            7,
            "GRFLoadError: Invalid severity id {}. Setting to 2 (non-fatal error).",
            severity
        );
        severity = 2;
    } else if severity == 3 {
        // This is a fatal error, so make sure the GRF is deactivated and no more of it gets
        // loaded.
        disable_grf(STR_NULL, None);
    }

    if usize::from(message_id) >= MSGSTR.len() && message_id != 0xFF {
        grf_msg!(7, "GRFLoadError: Invalid message id.");
        return Ok(());
    }

    if buf.remaining() <= 1 {
        grf_msg!(7, "GRFLoadError: No message data supplied.");
        return Ok(());
    }

    // An error may be emitted multiple times in different loading stages. Re-use if so.
    // SAFETY: The module's contract; the access ends with its statement.
    let (config, nfo_line) = unsafe { ((*gps).grfconfig, (*gps).nfo_line) };
    let error = crate::newgrf_config::find_or_emplace_error(
        config,
        SEVSTR[usize::from(severity)],
        nfo_line,
        STR_NULL,
    );

    if message_id == 0xFF {
        // This is a custom error message.
        if buf.has_data(1) {
            let message = buf.read_string();
            // SAFETY: The reader returns bytes of its pseudo sprite, which outlives the call.
            let message = unsafe { crate::utf8::borrow(message.0, message.1) };

            let custom_message = translate_ttdpatch_codes(
                s.text(),
                grffile.grfid(),
                lang,
                true,
                message,
                StringControlCode::SCC_RAW_STRING_POINTER,
            );
            // SAFETY: The module's contract.
            unsafe { (*error).custom_message = NativeVec::from_vec(custom_message) };
        } else {
            grf_msg!(7, "GRFLoadError: No custom message supplied.");
            // SAFETY: As above.
            unsafe { (*error).custom_message.clear() };
        }
    } else {
        // SAFETY: As above.
        unsafe { (*error).message = MSGSTR[usize::from(message_id)] };
    }

    if buf.has_data(1) {
        let data = buf.read_string();
        // SAFETY: As above.
        let data = unsafe { crate::utf8::borrow(data.0, data.1) };

        let data = translate_ttdpatch_codes(
            s.text(),
            grffile.grfid(),
            lang,
            true,
            data,
            StringControlCode::SCC_NEWGRF_PRINT_WORD_STRING_ID,
        );
        // SAFETY: As above.
        unsafe { (*error).data = NativeVec::from_vec(data) };
    } else {
        grf_msg!(7, "GRFLoadError: No message data supplied.");
        // SAFETY: As above.
        unsafe { (*error).data.clear() };
    }

    // Only two parameter numbers can be used in the string.
    let mut i = 0;
    // SAFETY: As above; each access ends with its statement.
    while i < unsafe { (*error).param_value.len() } && buf.has_data(1) {
        let param_number = u32::from(buf.read_byte()?);
        let value = grffile.get_param(param_number);
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*error).param_value[i] = value };
        i += 1;
    }
    Ok(())
}
