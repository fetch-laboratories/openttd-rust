/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The row of Allegro in `SurveyLibraries`.

use super::Row;

/// The version of the installed library; no row in a build without it.
pub(super) fn rows() -> Vec<Row> {
    Vec::from([
        #[cfg(feature = "allegro")]
        (
            "allegro",
            crate::json::Value::String(crate::allegro_s::version().to_bytes().to_vec()),
        ),
    ])
}
