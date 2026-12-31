/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of SDL2 in `SurveyLibraries`.

use crate::json::Value;

/// Sets the version of the installed library.
#[cfg(feature = "sdl2")]
pub(super) fn survey(survey: &mut Value) {
    let [major, minor, patch] = crate::sdl2_s::version();
    survey.set("sdl2", format!("{major}.{minor}.{patch}").into());
}

/// Sets nothing: the build has no SDL2.
#[cfg(not(feature = "sdl2"))]
pub(super) const fn survey(_survey: &mut Value) {}
