/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The row of Fontconfig in `SurveyLibraries`.

use super::Row;

/// The version of the installed library; no row in a build without it.
pub(super) fn rows() -> Vec<Row> {
    Vec::from([
        #[cfg(feature = "fontconfig")]
        ("fontconfig", {
            let version = crate::fontconfig::version();
            let [major, minor, patch] = [version / 10000, (version / 100) % 100, version % 100];
            format!("{major}.{minor}.{patch}").into()
        }),
    ])
}
