/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/http_winhttp.cpp`: `WinHTTP`-based implementation for HTTP requests.
//!
//! No thread is started here: the system calls [`static_winhttp_callback`] on its own threads,
//! and also inside a call to `WinHTTP`. So no lock is held across one.
//!
//! Safety contract: a request's handles are live from the calls that open them to `close`. The
//! system's context of a request owns a reference to it, which it gives back with the last
//! callback of the request's handle, `HANDLE_CLOSING`; so the request, its data and its read
//! buffer outlive every use the system makes of them, also after `close`. (The original deletes
//! the request while the system may still call back.) Each `SAFETY` line below cites this
//! contract.

use crate::debug::{Bytes, debug, format, lock};
use crate::http::{HTTP_429_TOO_MANY_REQUESTS, HttpCallback};
use crate::http_shared::{HttpCallbacks, HttpThreadSafeCallback};
use crate::os_abstraction::format_message;
use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS,
    WINHTTP_CALLBACK_STATUS_CLOSING_CONNECTION, WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER,
    WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER, WINHTTP_CALLBACK_STATUS_CONNECTION_CLOSED,
    WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE, WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING,
    WINHTTP_CALLBACK_STATUS_HANDLE_CREATED, WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE,
    WINHTTP_CALLBACK_STATUS_NAME_RESOLVED, WINHTTP_CALLBACK_STATUS_READ_COMPLETE,
    WINHTTP_CALLBACK_STATUS_RECEIVING_RESPONSE, WINHTTP_CALLBACK_STATUS_REDIRECT,
    WINHTTP_CALLBACK_STATUS_REQUEST_ERROR, WINHTTP_CALLBACK_STATUS_REQUEST_SENT,
    WINHTTP_CALLBACK_STATUS_RESOLVING_NAME, WINHTTP_CALLBACK_STATUS_RESPONSE_RECEIVED,
    WINHTTP_CALLBACK_STATUS_SECURE_FAILURE, WINHTTP_CALLBACK_STATUS_SENDING_REQUEST,
    WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE, WINHTTP_FLAG_ASYNC, WINHTTP_FLAG_SECURE,
    WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetStatusCallback, WinHttpSetTimeouts,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_HMODULE, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::core::w;

/// `_winhttp_session`.
static WINHTTP_SESSION: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// `NetworkHTTPRequest`: single HTTP request.
struct NetworkHttpRequest {
    /// URI to connect to.
    uri: Vec<u8>,
    /// Callback to send data back on.
    callback: Arc<HttpThreadSafeCallback>,
    /// Data to send, if any.
    data: Vec<u8>,

    /// Current connection object.
    connection: AtomicPtr<c_void>,
    /// Current request object.
    request: AtomicPtr<c_void>,
    /// Whether we are finished with the request.
    finished: AtomicBool,
    /// Current redirect depth we are in.
    depth: AtomicI32,
    /// What the system reads into, from `WinHttpReadData` to its callback.
    buffer: Mutex<Option<Vec<u8>>>,
}

/// `_http_requests`.
static HTTP_REQUESTS: Mutex<Vec<Arc<NetworkHttpRequest>>> = Mutex::new(Vec::new());
/// `_new_http_requests`.
static NEW_HTTP_REQUESTS: Mutex<Vec<Arc<NetworkHttpRequest>>> = Mutex::new(Vec::new());
/// The callbacks of the requests.
static HTTP_CALLBACKS: HttpCallbacks = HttpCallbacks::new();

/// `std::wstring(text.begin(), text.end())`, with a NUL behind it: each `char`, which has a sign,
/// widened by itself.
fn widen(text: &[u8]) -> Vec<u16> {
    text.iter()
        .map(|&byte| i16::from(byte.cast_signed()).cast_unsigned())
        .chain([0])
        .collect()
}

/// `GetLastErrorAsString`.
#[expect(unsafe_code, reason = "system calls over a static name")]
fn get_last_error_as_string() -> Vec<u8> {
    // SAFETY: The first call takes nothing. The library is loaded, as this module imports it.
    let (error_code, module) = unsafe { (GetLastError(), GetModuleHandleW(w!("winhttp.dll"))) };
    format_message(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_FROM_HMODULE | FORMAT_MESSAGE_IGNORE_INSERTS,
        module,
        error_code,
    )
    .unwrap_or_else(|| format(format_args!("unknown error {error_code}")))
}

impl NetworkHttpRequest {
    /// Create a new HTTP request.
    /// - `uri`: the URI to connect to (`https://.../..`).
    /// - `callback`: the callback to send data back on.
    /// - `data`: the data we want to send. When non-empty, this will be a POST request, otherwise
    ///   a GET request.
    fn new(uri: Vec<u8>, callback: Box<dyn HttpCallback>, data: Vec<u8>) -> Self {
        Self {
            uri,
            callback: HTTP_CALLBACKS.add(callback),
            data,
            connection: AtomicPtr::new(null_mut()),
            request: AtomicPtr::new(null_mut()),
            finished: AtomicBool::new(false),
            depth: AtomicI32::new(0),
            buffer: Mutex::new(None),
        }
    }

    /// `_winhttp`'s handle of this request.
    fn request(&self) -> *mut c_void {
        self.request.load(Ordering::SeqCst)
    }

    /// Tell the game that the request failed, and finish it.
    fn fail(&self) {
        self.callback.on_failure();
        self.finished.store(true, Ordering::SeqCst);
    }

    /// `WinHttpCallback`: callback from the `WinHTTP` library, called when-ever something changes
    /// about the HTTP request status.
    ///
    /// The callback needs to call some `WinHttp` functions for certain states, so `WinHttp` continues
    /// to read the request. This also allows us to abort when things go wrong, by simply not
    /// calling those functions.
    /// Comments with "Next step:" mark where `WinHttp` needs a call to continue.
    /// - `code`: the code of the event.
    /// - `info`: the information about the event.
    /// - `length`: the length of the information.
    ///
    /// # Safety
    /// The module's contract, and `info` is the system's information about the event `code`.
    #[expect(unsafe_code, reason = "WinHTTP calls on this request's handle")]
    unsafe fn winhttp_callback(&self, code: u32, info: *mut c_void, length: u32) {
        if self.finished.load(Ordering::SeqCst) {
            return;
        }

        match code {
            WINHTTP_CALLBACK_STATUS_RESOLVING_NAME
            | WINHTTP_CALLBACK_STATUS_NAME_RESOLVED
            | WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER
            | WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER
            | WINHTTP_CALLBACK_STATUS_SENDING_REQUEST
            | WINHTTP_CALLBACK_STATUS_REQUEST_SENT
            | WINHTTP_CALLBACK_STATUS_RECEIVING_RESPONSE
            | WINHTTP_CALLBACK_STATUS_RESPONSE_RECEIVED
            | WINHTTP_CALLBACK_STATUS_CLOSING_CONNECTION
            | WINHTTP_CALLBACK_STATUS_CONNECTION_CLOSED
            | WINHTTP_CALLBACK_STATUS_HANDLE_CREATED
            | WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => {
                /* We don't care about these events, and explicitly ignore them. */
            }

            WINHTTP_CALLBACK_STATUS_REDIRECT => {
                /* Make sure we are not in a redirect loop. */
                if self.depth.fetch_add(1, Ordering::SeqCst) > 5 {
                    debug!(net, 0, "HTTP request failed: too many redirects");
                    self.fail();
                }
            }

            WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => {
                /* Next step: read response. */
                // SAFETY: The module's contract.
                unsafe { WinHttpReceiveResponse(self.request(), null_mut()) };
            }

            WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => self.headers_available(),

            WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE => {
                /* Retrieve the amount of data available to process. */
                // SAFETY: The caller's contract: the information is a `DWORD`.
                let size = unsafe { info.cast::<u32>().read() };

                /* Next step: read the data in a temporary allocated buffer. */
                let mut buffer = (size != 0).then(|| vec![0_u8; size as usize]);
                let data = buffer.as_mut().map_or(null_mut(), Vec::as_mut_ptr);
                *lock(&self.buffer) = buffer;
                // SAFETY: The module's contract; the buffer is writable for `size` bytes, and
                // stays in this request until the callback below takes it.
                unsafe { WinHttpReadData(self.request(), data.cast(), size, null_mut()) };
            }

            WINHTTP_CALLBACK_STATUS_READ_COMPLETE => {
                debug!(net, 6, "HTTP callback: {} bytes", length);

                let mut data = lock(&self.buffer).take();
                if let Some(data) = &mut data {
                    data.truncate(length as usize);
                }
                self.callback.on_receive_data(data);

                if length == 0 {
                    /* Next step: no more data available: request is finished. */
                    self.finished.store(true, Ordering::SeqCst);
                    debug!(net, 1, "HTTP request succeeded");
                } else {
                    /* Next step: query for more data. */
                    // SAFETY: The module's contract.
                    unsafe { WinHttpQueryDataAvailable(self.request(), null_mut()) };
                }
            }

            WINHTTP_CALLBACK_STATUS_SECURE_FAILURE | WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => {
                debug!(
                    net,
                    0,
                    "HTTP request failed: {}",
                    Bytes(&get_last_error_as_string())
                );
                self.fail();
            }

            _ => {
                debug!(
                    net,
                    0, "HTTP request failed: unexpected callback code 0x{:x}", code
                );
                self.fail();
            }
        }
    }

    /// `WinHttpCallback` for `WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE`.
    #[expect(unsafe_code, reason = "WinHTTP calls on this request's handle")]
    fn headers_available(&self) {
        /* Retrieve the status code. */
        let mut status_code = 0_u32;
        // `sizeof(DWORD)`.
        let mut status_code_size = 4;
        // SAFETY: The module's contract; the status code is writable for the size given.
        unsafe {
            WinHttpQueryHeaders(
                self.request(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status_code).cast(),
                &raw mut status_code_size,
                null_mut(),
            );
        }
        debug!(net, 3, "HTTP request status code: {}", status_code);

        /* If there is any error, we simply abort the request. */
        if status_code >= 400 {
            /* No need to be verbose about rate limiting. */
            debug!(
                net,
                c_int::from(status_code == HTTP_429_TOO_MANY_REQUESTS.cast_unsigned()),
                "HTTP request failed: status-code {}",
                status_code
            );
            self.fail();
            return;
        }

        /* Next step: query for any data. */
        // SAFETY: The module's contract.
        unsafe { WinHttpQueryDataAvailable(self.request(), null_mut()) };
    }

    /// `Connect`: start the HTTP request handling.
    ///
    /// This is done in an async manner, so we can do other things while waiting for the HTTP
    /// request to finish. The actual receiving of the data is done in `receive`.
    #[expect(
        unsafe_code,
        reason = "WinHTTP calls over local buffers and this request's data"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's casts of lengths to `DWORD`"
    )]
    fn connect(self: &Arc<Self>) {
        debug!(net, 1, "HTTP request to {}", Bytes(&self.uri));

        let mut scheme = [0_u16; 32];
        let mut hostname = [0_u16; 128];
        let mut url_path = [0_u16; 4096];

        /* Convert the URL to its components. */
        let mut url_components = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            lpszScheme: scheme.as_mut_ptr(),
            dwSchemeLength: scheme.len() as u32,
            lpszHostName: hostname.as_mut_ptr(),
            dwHostNameLength: hostname.len() as u32,
            lpszUrlPath: url_path.as_mut_ptr(),
            dwUrlPathLength: url_path.len() as u32,
            ..URL_COMPONENTS::default()
        };
        // SAFETY: The module's contract; the URL ends in a NUL, and each buffer is writable for
        // the length given and holds a NUL whatever the first call does. The session is null or
        // live.
        let connection = unsafe {
            WinHttpCrackUrl(widen(&self.uri).as_ptr(), 0, 0, &raw mut url_components);

            /* Create the HTTP connection. */
            WinHttpConnect(
                WINHTTP_SESSION.load(Ordering::SeqCst),
                url_components.lpszHostName,
                url_components.nPort,
                0,
            )
        };
        self.connection.store(connection, Ordering::SeqCst);
        if connection.is_null() {
            debug!(
                net,
                0,
                "HTTP request failed: {}",
                Bytes(&get_last_error_as_string())
            );
            self.fail();
            return;
        }

        // SAFETY: As above, with the live connection.
        let request = unsafe {
            WinHttpOpenRequest(
                connection,
                if self.data.is_empty() {
                    w!("GET")
                } else {
                    w!("POST")
                },
                url_components.lpszUrlPath,
                null(),
                null(),
                null(),
                if url_components.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS {
                    WINHTTP_FLAG_SECURE
                } else {
                    0
                },
            )
        };
        self.request.store(request, Ordering::SeqCst);
        if request.is_null() {
            // SAFETY: The live connection, which nothing uses after this.
            unsafe { WinHttpCloseHandle(connection) };

            debug!(
                net,
                0,
                "HTTP request failed: {}",
                Bytes(&get_last_error_as_string())
            );
            self.fail();
            return;
        }

        /* Send the request (possibly with a payload). */
        // The reference of the system's context.
        let context = Arc::into_raw(Arc::clone(self)).expose_provenance();
        let size = self.data.len() as u32;
        // SAFETY: The module's contract; the headers end in a NUL, and the data lives as long as
        // the context.
        unsafe {
            if self.data.is_empty() {
                WinHttpSendRequest(request, null(), 0, null(), 0, 0, context);
            } else {
                /* When the payload starts with a '{', it is a JSON payload. */
                let content_type = if self.data.starts_with(b"{") {
                    w!("Content-Type: application/json\r\n")
                } else {
                    w!("Content-Type: application/x-www-form-urlencoded\r\n")
                };
                let data = self.data.as_ptr().cast();
                WinHttpSendRequest(request, content_type, u32::MAX, data, size, size, context);
            }
        }
    }

    /// `Receive`: poll and process the HTTP request/response. Returns true iff the request is
    /// done; no call to `receive` should be done after it returns true.
    fn receive(&self) -> bool {
        if self.callback.cancelled.load(Ordering::SeqCst) && !self.finished.load(Ordering::SeqCst) {
            debug!(net, 1, "HTTP request failed: cancelled by user");
            self.fail();
            /* Fall-through, as we are waiting for IsQueueEmpty() to happen. */
        }

        self.finished.load(Ordering::SeqCst) && self.callback.is_queue_empty()
    }

    /// `~NetworkHTTPRequest`: makes sure all handlers are closed. The system may still hold this
    /// request until it has closed them.
    #[expect(unsafe_code, reason = "closes this request's handles")]
    fn close(&self) {
        let request = self.request();
        if !request.is_null() {
            // SAFETY: The module's contract; nothing here uses the handles after this.
            unsafe {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(self.connection.load(Ordering::SeqCst));
            }
        }

        HTTP_CALLBACKS.remove(&self.callback);
    }
}

/// `StaticWinHttpCallback`.
///
/// # Safety
/// The module's contract: the system calls this, with zero or the context of a request.
#[expect(unsafe_code, reason = "a function the system calls with raw values")]
unsafe extern "system" fn static_winhttp_callback(
    _handle: *mut c_void,
    context: usize,
    code: u32,
    info: *mut c_void,
    length: u32,
) {
    if context == 0 {
        return;
    }

    let request = std::ptr::with_exposed_provenance::<NetworkHttpRequest>(context);
    // SAFETY: The module's contract: the context owns a reference until the last callback.
    unsafe {
        (*request).winhttp_callback(code, info, length);
        if code == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
            drop(Arc::from_raw(request));
        }
    }
}

/// `NetworkHTTPSocketHandler::Connect`: connect to the given URI.
/// - `uri`: the URI to connect to (`https://.../..`).
/// - `callback`: the callback to send data back on.
/// - `data`: the data we want to send. When non-empty, this will be a POST request, otherwise a
///   GET request.
///
/// A callback that fails at once may free what the URI came from, so `uri` is the caller's own copy.
pub(crate) fn connect(uri: &[u8], callback: Box<dyn HttpCallback>, data: Vec<u8>) {
    let request = Arc::new(NetworkHttpRequest::new(uri.to_vec(), callback, data));
    request.connect();

    lock(&NEW_HTTP_REQUESTS).push(request);
}

/// `NetworkHTTPSocketHandler::HTTPReceive`: do the receiving for all HTTP connections.
pub(crate) fn http_receive() {
    /* Process all callbacks. */
    HTTP_CALLBACKS.handle_queues();

    /* Process all requests. */
    let mut done = Vec::new();
    {
        let mut requests = lock(&HTTP_REQUESTS);
        /* We delay adding new requests, as Receive() below can cause a callback which adds a new requests. */
        requests.append(&mut lock(&NEW_HTTP_REQUESTS));

        requests.retain(|request| {
            let finished = request.receive();
            if finished {
                done.push(Arc::clone(request));
            }
            !finished
        });
    }
    for request in done {
        request.close();
    }
}

/// `NetworkHTTPInitialize`: initialize the HTTP socket handler. `revision` is
/// `GetNetworkRevisionString()`, for the user agent.
#[expect(unsafe_code, reason = "opens the WinHTTP session")]
pub(crate) fn network_http_initialize(revision: &[u8]) {
    /* We create a single session, from which we build up every other request. */
    let user_agent = widen(&format(format_args!("OpenTTD/{}", Bytes(revision))));
    // SAFETY: The module's contract; the user agent ends in a NUL, and the callback's function
    // lives for the process.
    unsafe {
        let session = WinHttpOpen(
            user_agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            WINHTTP_FLAG_ASYNC,
        );
        WINHTTP_SESSION.store(session, Ordering::SeqCst);

        /* Set the callback function for all requests. The "context" maps it back into the actual request instance. */
        WinHttpSetStatusCallback(
            session,
            Some(static_winhttp_callback),
            WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS,
            0,
        );

        /* 10 seconds timeout for requests. */
        WinHttpSetTimeouts(session, 10000, 10000, 10000, 10000);
    }
}

/// `NetworkHTTPUninitialize`: uninitialize the HTTP socket handler.
#[expect(unsafe_code, reason = "closes the WinHTTP session")]
pub(crate) fn network_http_uninitialize() {
    // SAFETY: The module's contract.
    unsafe { WinHttpCloseHandle(WINHTTP_SESSION.load(Ordering::SeqCst)) };
}

#[cfg(test)]
mod tests;
