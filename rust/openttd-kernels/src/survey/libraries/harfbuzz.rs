/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of `HarfBuzz` in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "harfbuzz-library")]
pub(super) fn survey(survey: &mut Value) {
    survey.set(
        "harfbuzz",
        Value::String(crate::harfbuzz::version().to_bytes().to_vec()),
    );
}

/// Sets nothing: the build has no `HarfBuzz`.
#[cfg(not(feature = "harfbuzz-library"))]
pub(super) const fn survey(_survey: &mut Value) {}
