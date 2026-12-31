/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of `FreeType` in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "freetype")]
pub(super) fn survey(survey: &mut Value) {
    let [major, minor, patch] = crate::freetype::version();
    survey.set("freetype", format!("{major}.{minor}.{patch}").into());
}

/// Sets nothing: the build has no `FreeType`.
#[cfg(not(feature = "freetype"))]
pub(super) const fn survey(_survey: &mut Value) {}
