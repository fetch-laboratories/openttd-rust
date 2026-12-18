/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to handle and issue log messages (`script/api/script_log.cpp`,
//! `script_log_types.hpp`).
//!
//! Each instance's log lines live in its host's owner (`script_host.rs`), which publishes
//! them through `Host::log_data` for the debug window. Every entry runs for the active
//! instance under the game-state mutex; no borrow of the lines is live across the `Debug`
//! print or the window call, which reads the newest line and can pause the script.

use crate::debug::{Bytes, Char, debug};
use crate::industrytype::NativeVec;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;

/// Log levels; the value is also fed to `Debug()`'s level (`ScriptLogTypes::ScriptLogType`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptLogType(i32);
crate::enum_type::impl_underlying!(ScriptLogType, i32; to_underlying, from_underlying);
impl ScriptLogType {
    /// Squirrel printed an error.
    pub const LOG_SQ_ERROR: Self = Self(0);
    /// User printed an error.
    pub const LOG_ERROR: Self = Self(1);
    /// Squirrel printed some info.
    pub const LOG_SQ_INFO: Self = Self(2);
    /// User printed some warning.
    pub const LOG_WARNING: Self = Self(3);
    /// User printed some info.
    pub const LOG_INFO: Self = Self(4);
}

crate::abi::shared_records! {
    fn abi_record;
    /// Internal representation of the log-data inside the script (`ScriptLogTypes::LogLine`).
    "OpenTTDScriptLogLine" ["script"] => pub struct LogLine {
        /// The text
        pub text: NativeVec<u8> => "RustVector<uint8_t>",
        /// Text type
        pub r#type: ScriptLogType,
        /// The text width
        pub width: u32,
    }
}

/// The most lines a log keeps.
const MAX_LINES: usize = 400;

/// `ScriptLog::Log`: log a message of `level` for the active instance.
pub(crate) fn log(level: ScriptLogType, message: &[u8]) {
    let (root_company, text) = crate::script_host::with_log_data(|log_data| {
        /* Limit the log to 400 lines. */
        if log_data.len() >= MAX_LINES {
            log_data.remove(0);
        }

        /* Cut string after first \n */
        let text = message
            .iter()
            .position(|&b| b == b'\n')
            .map_or(message, |end| &message[..end]);
        log_data.push(LogLine {
            text: NativeVec::from_vec(text.to_vec()),
            r#type: level,
            width: 0,
        });
        text
    });

    let logc = match level {
        ScriptLogType::LOG_SQ_ERROR => b'S',
        ScriptLogType::LOG_ERROR => b'E',
        ScriptLogType::LOG_SQ_INFO => b'P',
        ScriptLogType::LOG_WARNING => b'W',
        ScriptLogType::LOG_INFO => b'I',
        _ => b'?',
    };

    /* Also still print to debug window */
    debug!(
        script,
        level.to_underlying(),
        "[{}] [{}] {}",
        root_company.base(),
        Char(logc),
        Bytes(text)
    );
    invalidate_window_classes_data(
        WindowClass::WC_SCRIPT_DEBUG,
        i32::from(root_company.base()),
        false,
    );
}

/// `ScriptLog::Info`: print an Info message to the logs.
#[expect(dead_code, reason = "the script API bodies of #1243 call it")]
pub(crate) fn info(message: &[u8]) {
    log(ScriptLogType::LOG_INFO, message);
}

/// `ScriptLog::Warning`: print a Warning message to the logs.
#[expect(dead_code, reason = "the script API bodies of #1243 call it")]
pub(crate) fn warning(message: &[u8]) {
    log(ScriptLogType::LOG_WARNING, message);
}

/// `ScriptLog::Error`: print an Error message to the logs.
#[expect(dead_code, reason = "the script API bodies of #1243 call it")]
pub(crate) fn error(message: &[u8]) {
    log(ScriptLogType::LOG_ERROR, message);
}

/// [`log`] for the native facades and frames.
///
/// # Safety
/// `message` is readable for `size` bytes during the call.
#[expect(unsafe_code, reason = "the exported symbol and its byte span")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_log(level: i32, message: *const u8, size: usize) {
    // SAFETY: The caller's contract.
    let message = unsafe { crate::game_state::ffi_slice(message, size) };
    log(ScriptLogType::from_underlying(level), message);
}

#[cfg(test)]
mod tests;
