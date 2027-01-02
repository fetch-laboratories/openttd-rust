/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/http.h` and `http_none.cpp`: basic functions to send and receive HTTP packets.
//!
//! Windows' client is `http_winhttp.rs`. Everywhere else it is `http_curl.rs`, unless the build
//! found no libcurl: then every request fails.

#[cfg(any(windows, feature = "curl"))]
use std::ffi::c_int;

#[cfg(all(unix, feature = "curl"))]
use crate::http_curl as client;
#[cfg(windows)]
use crate::http_winhttp as client;

pub(crate) use client::{
    connect, http_receive, network_http_initialize, network_http_uninitialize,
};

/// `HTTP_429_TOO_MANY_REQUESTS`.
#[cfg(any(windows, feature = "curl"))]
pub(crate) const HTTP_429_TOO_MANY_REQUESTS: c_int = 429;

/// `HTTPCallback`: callback for when the HTTP handler has something to tell us.
///
/// The request owns it. Its three functions run on the thread that calls [`http_receive`], or
/// inside [`connect`] where a request fails at once. Another thread may drop it, so it holds
/// nothing bound to a thread.
pub(crate) trait HttpCallback: Send {
    /// `OnFailure`: an error has occurred and the connection has been closed.
    fn on_failure(&self);

    /// `OnReceiveData`: we're receiving data, or `None` when all data has been received.
    fn on_receive_data(&self, data: Option<&[u8]>);

    /// `IsCancelled`: check if there is a request to cancel the transfer.
    ///
    /// Cancellations are never instant, and can take a bit of time to be processed.
    fn is_cancelled(&self) -> bool;
}

/// `http_none.cpp`: no-op implementation for HTTP requests, for builds without an HTTP library.
#[cfg(all(unix, not(feature = "curl")))]
mod client {
    use super::HttpCallback;

    /// `NetworkHTTPSocketHandler::Connect`.
    pub(crate) fn connect(_uri: &[u8], callback: Box<dyn HttpCallback>, data: Vec<u8>) {
        /* No valid HTTP backend was compiled in, so we fail all HTTP requests. */
        callback.on_failure();
        drop((callback, data));
    }

    /// `NetworkHTTPSocketHandler::HTTPReceive`.
    pub(crate) fn http_receive() {}

    /// `NetworkHTTPInitialize`.
    pub(crate) fn network_http_initialize(_revision: &[u8]) {}

    /// `NetworkHTTPUninitialize`.
    pub(crate) fn network_http_uninitialize() {}
}

#[cfg(all(test, any(windows, feature = "curl")))]
mod tests;
