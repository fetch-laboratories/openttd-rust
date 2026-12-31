/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of Fontconfig in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "fontconfig")]
pub(super) fn survey(survey: &mut Value) {
    let version = crate::fontconfig::version();
    let [major, minor, patch] = [version / 10000, (version / 100) % 100, version % 100];
    survey.set("fontconfig", format!("{major}.{minor}.{patch}").into());
}

/// Sets nothing: the build has no Fontconfig.
#[cfg(not(feature = "fontconfig"))]
pub(super) const fn survey(_survey: &mut Value) {}
