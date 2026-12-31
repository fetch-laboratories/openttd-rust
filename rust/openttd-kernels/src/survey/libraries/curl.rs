/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The rows of libcurl in `SurveyLibraries`.

use super::Row;

/// The versions of the installed library and of its library for TLS; no row in a build without it.
#[cfg(all(unix, feature = "curl"))]
pub(super) fn rows() -> Vec<Row> {
    use crate::json::Value;

    let (version, ssl_version) = crate::http_curl::version();
    let ssl_version = ssl_version.unwrap_or_else(|| b"none".to_vec());
    vec![
        ("curl", Value::String(version)),
        ("curl_ssl", Value::String(ssl_version)),
    ]
}

/// No row: the build has no libcurl.
#[cfg(not(all(unix, feature = "curl")))]
pub(super) const fn rows() -> Vec<Row> {
    Vec::new()
}
