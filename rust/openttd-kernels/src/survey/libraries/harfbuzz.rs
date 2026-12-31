/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The row of `HarfBuzz` in `SurveyLibraries`.

use super::Row;

/// The version of the installed library; no row in a build without it.
pub(super) fn rows() -> Vec<Row> {
    Vec::from([
        #[cfg(feature = "harfbuzz-library")]
        (
            "harfbuzz",
            crate::json::Value::String(crate::harfbuzz::version().to_bytes().to_vec()),
        ),
    ])
}
