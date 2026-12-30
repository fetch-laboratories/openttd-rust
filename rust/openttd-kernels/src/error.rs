/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to errors (`error.h`). The window and the queue of the errors that wait are in
//! `error_gui.rs` of `openttd-gui`, which the functions here call.

use crate::company_type::CompanyID;
use crate::geometry_type::Point;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::window::installed::rust_windows;

/// Message severity/type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarningLevel(u8);
crate::enum_type::impl_underlying!(WarningLevel, u8; #[cfg(test)] to_underlying);
impl WarningLevel {
    /// Used for DoCommand-like (and some non-fatal AI GUI) errors/information.
    pub const WL_INFO: Self = Self(0);
    /// Other information.
    pub const WL_WARNING: Self = Self(1);
    /// Errors (eg. saving/loading failed).
    pub const WL_ERROR: Self = Self(2);
    /// Critical errors, the `MessageBox` is shown in all cases.
    pub const WL_CRITICAL: Self = Self(3);
}

/// The data of the error message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorMessageData {
    /// Whether the error message is critical.
    pub is_critical: bool,
    /// General error message showed in first line. Must be valid.
    pub summary_msg: EncodedString,
    /// Detailed error message showed in second line. Can be empty.
    pub detailed_msg: EncodedString,
    /// Extra error message shown in third line. Can be empty.
    pub extra_msg: EncodedString,
    /// Position of the error message window.
    pub position: Point,
    /// Company belonging to the face being shown. `CompanyID::Invalid` if no face present.
    pub company: CompanyID,
}

impl ErrorMessageData {
    /// `HasFace`: check whether error window shall display a company manager face.
    #[must_use]
    pub fn has_face(&self) -> bool {
        self.company != CompanyID::Invalid
    }
}

/// `ShowErrorMessage`: display an error message in a window.
///
/// - `summary_msg`: general error message showed in first line. Must be valid.
/// - `detailed_msg`: detailed error message showed in second line. Can be empty.
/// - `wl`: message severity.
/// - `x`: world X position (`TileVirtX`) of the error location. Set both x and y to 0 to
///   just center the message when there is no related error tile.
/// - `y`: world Y position (`TileVirtY`) of the error location. Set both x and y to 0 to
///   just center the message when there is no related error tile.
/// - `extra_msg`: extra error message shown in third line. Can be empty.
/// - `company`: company belonging to the face being shown; `CompanyID::Invalid` if no face.
pub(crate) fn show_error_message(
    summary_msg: &EncodedString,
    detailed_msg: &EncodedString,
    wl: WarningLevel,
    x: i32,
    y: i32,
    extra_msg: &EncodedString,
    company: CompanyID,
) {
    let data = ErrorMessageData {
        is_critical: wl == WarningLevel::WL_CRITICAL,
        summary_msg: summary_msg.clone(),
        detailed_msg: detailed_msg.clone(),
        extra_msg: extra_msg.clone(),
        position: Point { x, y },
        company,
    };
    (rust_windows().show_error_message)(wl, data);
}

/// `GetEncodedStringIfValid` (`strings_func.h`): encode a string with no parameters into an encoded
/// string, if the string id is valid.
fn get_encoded_string_if_valid(str: StringID) -> EncodedString {
    if str == StringID::INVALID_STRING_ID {
        return EncodedString::default();
    }
    get_encoded_string(str, &[])
}

/// `ShowErrorMessage`: display an error message in a window, for the result of a command.
/// Note: `CommandCost` errors are always severity level `WL_INFO`.
///
/// `x` and `y` are as for [`show_error_message`]. `cc` contains the optional detailed and extra error
/// messages shown in the second and third lines (can be empty). Its encoded message goes to the
/// window, as in the original: whoever gets the result afterwards finds none.
pub(crate) fn show_command_error(summary_msg: &EncodedString, x: i32, y: i32, cc: Cost<'_>) {
    let mut error = cc.take_encoded_message();
    if error.is_empty() {
        error = get_encoded_string_if_valid(cc.get_error_message());
    }

    show_error_message(
        summary_msg,
        &error,
        WarningLevel::WL_INFO,
        x,
        y,
        &get_encoded_string_if_valid(cc.get_extra_error_message()),
        cc.get_error_owner(),
    );
}

/// `ShowErrorMessage` for the result of a command that C++ holds.
///
/// # Safety
/// `summary_msg` views the bytes of an `EncodedString`, and `cc` is a live `CommandCost`.
#[expect(unsafe_code, reason = "a C ABI export over the caller's objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_command_error(
    summary_msg: ByteSpan,
    x: i32,
    y: i32,
    cc: *mut CommandCost,
) {
    // SAFETY: This function's contract; the borrow ends with the copy.
    let summary_msg = EncodedString::from_native(unsafe { summary_msg.bytes() });
    let costs = (crate::command_post::services().command)().cost;
    show_command_error(&summary_msg, x, y, Cost(cc, costs));
}

/// `ScheduleErrorMessage(ErrorMessageData(summary_msg, detailed_msg, is_critical))`: schedule an
/// error, which is shown once the game has windows.
pub(crate) fn schedule_error_message(
    summary_msg: &EncodedString,
    detailed_msg: &EncodedString,
    is_critical: bool,
) {
    (rust_windows().schedule_error_message)(ErrorMessageData {
        is_critical,
        summary_msg: summary_msg.clone(),
        detailed_msg: detailed_msg.clone(),
        extra_msg: EncodedString::default(),
        position: Point::default(),
        company: CompanyID::Invalid,
    });
}

#[cfg(test)]
mod tests {
    use super::WarningLevel;
    use crate::company_type::CompanyID;
    use crate::news_func::testing::{Effect, encoded, take};
    use crate::strings_func::get_encoded_string;
    use crate::strings_type::{EncodedString, StringID};

    /// Each of the seven arguments reaches the native call unchanged and in its position.
    #[test]
    fn show_error_message_passes_each_argument_in_order() {
        take();
        super::show_error_message(
            &get_encoded_string(StringID::from_base(1), &[]),
            &get_encoded_string(StringID::from_base(2), &[]),
            WarningLevel::WL_WARNING,
            -5,
            7,
            &get_encoded_string(StringID::from_base(3), &[]),
            CompanyID::from_base(4),
        );
        super::show_error_message(
            &get_encoded_string(StringID::from_base(8), &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
        assert_eq!(
            take(),
            [
                Effect::ShowErrorMessage {
                    summary_msg: encoded(1, &[]),
                    detailed_msg: encoded(2, &[]),
                    wl: 1,
                    x: -5,
                    y: 7,
                    extra_msg: encoded(3, &[]),
                    company: 4,
                },
                Effect::ShowErrorMessage {
                    summary_msg: encoded(8, &[]),
                    detailed_msg: Vec::new(),
                    wl: 3,
                    x: 0,
                    y: 0,
                    extra_msg: Vec::new(),
                    company: 0xFF,
                },
            ]
        );
    }
}
