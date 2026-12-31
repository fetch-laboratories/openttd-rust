/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of Allegro in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "allegro")]
pub(super) fn survey(survey: &mut Value) {
    survey.set(
        "allegro",
        Value::String(crate::allegro_s::version().to_bytes().to_vec()),
    );
}

/// Sets nothing: the build has no Allegro.
#[cfg(not(feature = "allegro"))]
pub(super) const fn survey(_survey: &mut Value) {}
