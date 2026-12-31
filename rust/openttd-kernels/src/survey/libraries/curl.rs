/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The part of libcurl in `SurveyLibraries`.

use crate::json::Value;

/// Sets the versions of the installed library and of its library for TLS.
#[cfg(all(unix, feature = "curl"))]
pub(super) fn survey(survey: &mut Value) {
    let (version, ssl_version) = crate::http_curl::version();
    survey.set("curl", Value::String(version));
    let ssl_version = ssl_version.unwrap_or_else(|| b"none".to_vec());
    survey.set("curl_ssl", Value::String(ssl_version));
}

/// Sets nothing: the build has no libcurl.
#[cfg(not(all(unix, feature = "curl")))]
pub(super) const fn survey(_survey: &mut Value) {}
