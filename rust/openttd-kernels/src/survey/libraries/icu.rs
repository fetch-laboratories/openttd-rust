/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of ICU in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "icu-i18n")]
pub(super) fn survey(survey: &mut Value) {
    survey.set("icu_i18n", Value::String(crate::icu::version()));
}

/// Sets nothing: the build has no ICU.
#[cfg(not(feature = "icu-i18n"))]
pub(super) const fn survey(_survey: &mut Value) {}
