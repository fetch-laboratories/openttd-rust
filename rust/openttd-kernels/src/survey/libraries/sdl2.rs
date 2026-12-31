/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The row of SDL2 in `SurveyLibraries`.

use super::Row;

/// The version of the installed library; no row in a build without it.
pub(super) fn rows() -> Vec<Row> {
    Vec::from([
        #[cfg(feature = "sdl2")]
        ("sdl2", {
            let [major, minor, patch] = crate::sdl2_s::version();
            format!("{major}.{minor}.{patch}").into()
        }),
    ])
}
