/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The row of ICU in `SurveyLibraries`.

use super::Row;

/// The version of the installed library; no row in a build without it.
pub(super) fn rows() -> Vec<Row> {
    Vec::from([
        #[cfg(feature = "icu-i18n")]
        (
            "icu_i18n",
            crate::json::Value::String(crate::icu::version()),
        ),
    ])
}
