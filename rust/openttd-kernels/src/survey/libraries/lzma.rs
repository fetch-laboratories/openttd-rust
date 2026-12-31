/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of liblzma in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "liblzma")]
pub(super) fn survey(survey: &mut Value) {
    survey.set(
        "lzma",
        Value::String(crate::lzma::version().to_bytes().to_vec()),
    );
}

/// Sets nothing: the build has no liblzma.
#[cfg(not(feature = "liblzma"))]
pub(super) const fn survey(_survey: &mut Value) {}
