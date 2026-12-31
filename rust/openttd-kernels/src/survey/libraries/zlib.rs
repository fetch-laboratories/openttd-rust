/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of zlib in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "zlib")]
pub(super) fn survey(survey: &mut Value) {
    survey.set(
        "zlib",
        Value::String(crate::zlib::version().to_bytes().to_vec()),
    );
}

/// Sets nothing: the build has no zlib.
#[cfg(not(feature = "zlib"))]
pub(super) const fn survey(_survey: &mut Value) {}
