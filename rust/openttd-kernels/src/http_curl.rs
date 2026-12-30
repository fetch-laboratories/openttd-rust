/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/http_curl.cpp`: CURL-based implementation for HTTP requests.
//!
//! The feature `curl` builds this module, and `CMake` sets it where it finds the library.
//!
//! Safety contract: one worker thread owns the handle, from `curl_easy_init` to
//! `curl_easy_cleanup`. An option is set with a value of the type libcurl reads for it, and what
//! a pointer option names lives until the transfer ends. libcurl calls the two callbacks inside
//! `curl_easy_perform` only, with the pointer their option gave. Each `SAFETY` line below cites
//! this contract.

use crate::debug::{Bytes, debug, format, lock};
use crate::fileio_func::file_exists;
use crate::http::{HTTP_429_TOO_MANY_REQUESTS, HttpCallback};
use crate::http_shared::{HttpCallbacks, HttpThreadSafeCallback};
use crate::services_assert::native_assert;
use crate::stdio::c_string;
use crate::thread::start_new_thread;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

/// The functions, types and constants of `curl/curl.h` that this module uses.
mod curl {
    use std::ffi::{c_char, c_int, c_long, c_uint, c_void};

    /// `CURL`: a handle.
    pub(super) enum Handle {}
    /// `curl_version_info_data`, up to the last member that is read. These members are in every
    /// form of the record.
    #[repr(C)]
    pub(super) struct VersionInfo {
        _age: c_int,
        pub(super) version: *const c_char,
        _version_num: c_uint,
        _host: *const c_char,
        _features: c_int,
        pub(super) ssl_version: *const c_char,
    }
    /// `struct curl_slist`: a list of strings.
    pub(super) enum CurlSlist {}
    /// `CURLcode`.
    pub(super) type CURLcode = c_int;
    /// `CURLoption`.
    pub(super) type CURLoption = c_int;

    pub(super) const CURLE_OK: CURLcode = 0;
    pub(super) const CURL_GLOBAL_DEFAULT: c_long = 3;
    pub(super) const CURLINFO_RESPONSE_CODE: c_int = 0x20_0002;

    pub(super) const CURLOPT_BUFFERSIZE: CURLoption = 98;
    pub(super) const CURLOPT_CAINFO: CURLoption = 10_065;
    pub(super) const CURLOPT_CAPATH: CURLoption = 10_097;
    pub(super) const CURLOPT_CONNECTTIMEOUT: CURLoption = 78;
    pub(super) const CURLOPT_FAILONERROR: CURLoption = 45;
    pub(super) const CURLOPT_FOLLOWLOCATION: CURLoption = 52;
    pub(super) const CURLOPT_HTTPHEADER: CURLoption = 10_023;
    pub(super) const CURLOPT_MAXREDIRS: CURLoption = 68;
    pub(super) const CURLOPT_NOPROGRESS: CURLoption = 43;
    pub(super) const CURLOPT_POST: CURLoption = 47;
    pub(super) const CURLOPT_POSTFIELDS: CURLoption = 10_015;
    pub(super) const CURLOPT_SSL_VERIFYHOST: CURLoption = 81;
    pub(super) const CURLOPT_SSL_VERIFYPEER: CURLoption = 64;
    pub(super) const CURLOPT_URL: CURLoption = 10_002;
    pub(super) const CURLOPT_USERAGENT: CURLoption = 10_018;
    pub(super) const CURLOPT_VERBOSE: CURLoption = 41;
    pub(super) const CURLOPT_WRITEDATA: CURLoption = 10_001;
    pub(super) const CURLOPT_WRITEFUNCTION: CURLoption = 20_011;
    pub(super) const CURLOPT_XFERINFODATA: CURLoption = 10_057;
    pub(super) const CURLOPT_XFERINFOFUNCTION: CURLoption = 20_219;

    /// The library's functions.
    macro_rules! curl_functions {
        ($($functions:tt)*) => {
            #[expect(unsafe_code, reason = "the libcurl library's C functions")]
            unsafe extern "C" {
                $($functions)*
            }
        };
    }

    curl_functions! {
        pub(super) fn curl_easy_cleanup(curl: *mut Handle);
        pub(super) fn curl_easy_getinfo(curl: *mut Handle, info: c_int, ...) -> CURLcode;
        pub(super) fn curl_easy_init() -> *mut Handle;
        pub(super) fn curl_easy_perform(curl: *mut Handle) -> CURLcode;
        pub(super) fn curl_easy_reset(curl: *mut Handle);
        pub(super) fn curl_easy_setopt(curl: *mut Handle, option: CURLoption, ...) -> CURLcode;
        pub(super) fn curl_easy_strerror(code: CURLcode) -> *const c_char;
        pub(super) fn curl_global_cleanup();
        pub(super) fn curl_global_init(flags: c_long) -> CURLcode;
        pub(super) fn curl_slist_append(
            list: *mut CurlSlist,
            string: *const c_char,
        ) -> *mut CurlSlist;
        pub(super) fn curl_slist_free_all(list: *mut CurlSlist);
        pub(super) fn curl_version_info(age: c_int) -> *const VersionInfo;
    }

    /// `CURLOPT_WRITEFUNCTION`.
    pub(super) type WriteFunction =
        unsafe extern "C" fn(*mut c_char, usize, usize, *mut c_void) -> usize;
    /// `CURLOPT_XFERINFOFUNCTION`, whose counts are of the type `curl_off_t`.
    pub(super) type XferInfoFunction =
        unsafe extern "C" fn(*mut c_void, i64, i64, i64, i64) -> c_int;
}
use curl::{CURLcode, CURLoption, Handle};

/// `curl_version_info`: the versions of the installed library and, if it has one, of its library
/// for TLS. They are copies, as another call may write the library's record and texts again.
#[expect(unsafe_code, reason = "reads the library's record")]
pub(crate) fn version() -> (Vec<u8>, Option<Vec<u8>>) {
    // SAFETY: The call reads its argument at most. Its record and texts live for the process, and
    // each is read before anything else runs; a text that is not there is null.
    unsafe {
        let curl_v = curl::curl_version_info(0);
        let copy = |text: *const c_char| CStr::from_ptr(text).to_bytes().to_vec();
        let version = copy((&raw const (*curl_v).version).read());
        let ssl_version = (&raw const (*curl_v).ssl_version).read();
        (version, (!ssl_version.is_null()).then(|| copy(ssl_version)))
    }
}

/// List of certificate bundles, depending on OS. Taken from: <https://go.dev/src/crypto/x509/root_linux.go>.
const CERTIFICATE_FILES: [&str; 6] = [
    "/etc/ssl/certs/ca-certificates.crt", // Debian/Ubuntu/Gentoo etc.
    "/etc/pki/tls/certs/ca-bundle.crt",   // Fedora/RHEL 6
    "/etc/ssl/ca-bundle.pem",             // OpenSUSE
    "/etc/pki/tls/cacert.pem",            // OpenELEC
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem", // CentOS/RHEL 7
    "/etc/ssl/cert.pem",                  // Alpine Linux
];
/// List of certificate directories, depending on OS. Taken from: <https://go.dev/src/crypto/x509/root_linux.go>.
const CERTIFICATE_DIRECTORIES: [&str; 3] = [
    "/etc/ssl/certs",               // SLES10/SLES11, https://golang.org/issue/12139
    "/etc/pki/tls/certs",           // Fedora/RHEL
    "/system/etc/security/cacerts", // Android
];

/// The callbacks of the requests.
static HTTP_CALLBACKS: HttpCallbacks = HttpCallbacks::new();

/// `NetworkHTTPRequest`: single HTTP request.
struct NetworkHttpRequest {
    /// URI to connect to.
    uri: CString,
    /// Callback to send data back on.
    callback: Arc<HttpThreadSafeCallback>,
    /// Data to send, if any.
    data: Vec<u8>,
}

impl Drop for NetworkHttpRequest {
    fn drop(&mut self) {
        HTTP_CALLBACKS.remove(&self.callback);
    }
}

/// `_http_thread`.
static HTTP_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// `_http_thread_exit`.
static HTTP_THREAD_EXIT: AtomicBool = AtomicBool::new(false);
/// `_http_requests`, whose lock is `_http_mutex`.
static HTTP_REQUESTS: Mutex<VecDeque<NetworkHttpRequest>> = Mutex::new(VecDeque::new());
/// `_http_cv`.
static HTTP_CV: Condvar = Condvar::new();

/// What [`network_http_initialize`] finds for every request.
#[derive(Clone)]
struct Setup {
    /// `_http_ca_file`, if one was found.
    ca_file: Option<CString>,
    /// `_http_ca_path`, if one was found.
    ca_path: Option<CString>,
    /// The user agent, which names the game's revision.
    user_agent: CString,
}
static SETUP: Mutex<Option<Setup>> = Mutex::new(None);

/// Whether the worker thread has to end.
fn exiting() -> bool {
    HTTP_THREAD_EXIT.load(Ordering::SeqCst)
}

/// `NetworkHTTPSocketHandler::Connect`: connect to the given URI.
/// - `uri`: the URI to connect to (`https://.../..`).
/// - `callback`: the callback to send data back on.
/// - `data`: the data we want to send. When non-empty, this will be a POST request, otherwise a
///   GET request.
///
/// A callback that fails at once may free what the URI came from, so `uri` is the caller's own copy.
pub(crate) fn connect(uri: &[u8], callback: Box<dyn HttpCallback>, data: Vec<u8>) {
    let certificates = lock(&SETUP)
        .as_ref()
        .is_some_and(|setup| setup.ca_file.is_some() || setup.ca_path.is_some());
    if !certificates {
        callback.on_failure();
        return;
    }

    let mut requests = lock(&HTTP_REQUESTS);
    requests.push_back(NetworkHttpRequest {
        uri: c_string(uri),
        callback: HTTP_CALLBACKS.add(callback),
        data,
    });
    HTTP_CV.notify_one();
}

/// `NetworkHTTPSocketHandler::HTTPReceive`: do the receiving for all HTTP connections.
pub(crate) fn http_receive() {
    HTTP_CALLBACKS.handle_queues();
}

/// A type of value that [`curl_set_option`] passes on, as libcurl reads it.
trait OptionValue: Copy {}
impl OptionValue for c_long {}
impl<T> OptionValue for *const T {}
impl<T> OptionValue for *mut T {}
impl OptionValue for curl::WriteFunction {}
impl OptionValue for curl::XferInfoFunction {}

/// `CurlSetOption`.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "a libcurl call with an option's value")]
unsafe fn curl_set_option<T: OptionValue>(curl: *mut Handle, option: CURLoption, value: T) {
    // SAFETY: The caller's contract.
    let res = unsafe { curl::curl_easy_setopt(curl, option, value) };
    if res != curl::CURLE_OK {
        debug!(
            net,
            0, "Could not execute curl_easy_setopt for {} [{}]", option, res
        );
    }
}

/// Our callback function for received data, which we pipe back into the callback of the request.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "a function libcurl calls with raw pointers")]
unsafe extern "C" fn write_callback(
    ptr: *mut c_char,
    size: usize,
    nmemb: usize,
    userdata: *mut c_void,
) -> usize {
    let length = size * nmemb;
    debug!(net, 6, "HTTP callback: {} bytes", length);

    // SAFETY: The module's contract; libcurl's buffer is readable for the length.
    let (callback, data) = unsafe {
        (
            &*userdata.cast_const().cast::<HttpThreadSafeCallback>(),
            crate::services::ffi_slice(ptr.cast_const().cast::<u8>(), length),
        )
    };
    /* Copy the buffer out of CURL. */
    callback.on_receive_data(Some(data.to_vec()));

    length
}

/// The callback from which we can cancel.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "a function libcurl calls with raw pointers")]
unsafe extern "C" fn progress_callback(
    userdata: *mut c_void,
    _dltotal: i64,
    _dlnow: i64,
    _ultotal: i64,
    _ulnow: i64,
) -> c_int {
    // SAFETY: The module's contract.
    let callback = unsafe { &*userdata.cast_const().cast::<HttpThreadSafeCallback>() };
    c_int::from(callback.cancelled.load(Ordering::SeqCst) || exiting())
}

/// Process one request of `HttpThread`, on a handle that another request may have used.
#[expect(unsafe_code, reason = "libcurl calls on the worker's handle")]
fn perform(curl: *mut Handle, setup: &Setup, request: &NetworkHttpRequest) {
    let callback = &raw const *request.callback;
    let body = (!request.data.is_empty()).then(|| c_string(&request.data));
    let certificate =
        |path: &Option<CString>| path.as_deref().map_or(std::ptr::null(), CStr::as_ptr);
    let mut headers = std::ptr::null_mut();

    // SAFETY: The module's contract; `setup`, `request`, `body` and `headers` outlive the
    // transfer.
    let res = unsafe {
        /* Reset to default settings. */
        curl::curl_easy_reset(curl);

        if crate::debug::level(|s| s.net) >= 5 {
            curl_set_option::<c_long>(curl, curl::CURLOPT_VERBOSE, 1);
        }

        /* Setup some default options. */
        curl_set_option(curl, curl::CURLOPT_USERAGENT, setup.user_agent.as_ptr());
        curl_set_option::<c_long>(curl, curl::CURLOPT_FOLLOWLOCATION, 1);
        curl_set_option::<c_long>(curl, curl::CURLOPT_MAXREDIRS, 5);

        /* Ensure we validate the certificate and hostname of the server. */
        curl_set_option(curl, curl::CURLOPT_CAINFO, certificate(&setup.ca_file));
        curl_set_option(curl, curl::CURLOPT_CAPATH, certificate(&setup.ca_path));
        curl_set_option::<c_long>(curl, curl::CURLOPT_SSL_VERIFYHOST, 2);
        curl_set_option::<c_long>(curl, curl::CURLOPT_SSL_VERIFYPEER, 1);

        /* Give the connection about 10 seconds to complete. */
        curl_set_option::<c_long>(curl, curl::CURLOPT_CONNECTTIMEOUT, 10);

        /* Set a buffer of 100KiB, as the default of 16KiB seems a bit small. */
        curl_set_option::<c_long>(curl, curl::CURLOPT_BUFFERSIZE, 100 * 1024);

        /* Fail our call if we don't receive a 2XX return value. */
        curl_set_option::<c_long>(curl, curl::CURLOPT_FAILONERROR, 1);

        /* Prepare POST body and URI. */
        if let Some(body) = &body {
            /* When the payload starts with a '{', it is a JSON payload. */
            let content_type = if request.data.starts_with(b"{") {
                c"Content-Type: application/json"
            } else {
                c"Content-Type: application/x-www-form-urlencoded"
            };
            headers = curl::curl_slist_append(headers, content_type.as_ptr());

            curl_set_option::<c_long>(curl, curl::CURLOPT_POST, 1);
            curl_set_option(curl, curl::CURLOPT_POSTFIELDS, body.as_ptr());
            curl_set_option(curl, curl::CURLOPT_HTTPHEADER, headers);
        }
        curl_set_option(curl, curl::CURLOPT_URL, request.uri.as_ptr());

        /* Setup our (C-style) callback function which we pipe back into the callback. */
        curl_set_option::<curl::WriteFunction>(curl, curl::CURLOPT_WRITEFUNCTION, write_callback);
        curl_set_option(curl, curl::CURLOPT_WRITEDATA, callback);

        /* Create a callback from which we can cancel. Sadly, there is no other
         * thread-safe way to do this. If the connection went idle, it can take
         * up to a second before this callback is called. There is little we can
         * do about this. */
        curl_set_option::<c_long>(curl, curl::CURLOPT_NOPROGRESS, 0);
        curl_set_option::<curl::XferInfoFunction>(
            curl,
            curl::CURLOPT_XFERINFOFUNCTION,
            progress_callback,
        );
        curl_set_option(curl, curl::CURLOPT_XFERINFODATA, callback);

        /* Perform the request. */
        let res = curl::curl_easy_perform(curl);

        curl::curl_slist_free_all(headers);
        res
    };

    if res == curl::CURLE_OK {
        debug!(net, 1, "HTTP request succeeded");
        request.callback.on_receive_data(None);
    } else {
        report_failure(curl, res, &request.callback);
        request.callback.on_failure();
    }

    /* Wait till the callback tells us all data is dequeued, or _http_thread_exit has been set. */
    request.callback.wait_till_empty_or_condition(exiting);
}

/// The message about a transfer that ended with `res`.
#[expect(unsafe_code, reason = "libcurl calls on the worker's handle")]
fn report_failure(curl: *mut Handle, res: CURLcode, callback: &HttpThreadSafeCallback) {
    let mut status_code: c_long = 0;
    // SAFETY: The module's contract; the call stores a `long`, and libcurl has a static text for
    // every code.
    let error = unsafe {
        curl::curl_easy_getinfo(curl, curl::CURLINFO_RESPONSE_CODE, &raw mut status_code);
        CStr::from_ptr(curl::curl_easy_strerror(res))
    };

    /* No need to be verbose about rate limiting. */
    let quiet = callback.cancelled.load(Ordering::SeqCst)
        || exiting()
        || status_code == c_long::from(HTTP_429_TOO_MANY_REQUESTS);
    debug!(
        net,
        c_int::from(quiet),
        "HTTP request failed: status_code: {}, error: {}",
        status_code,
        Bytes(error.to_bytes())
    );
}

/// `HttpThread`: the worker, which handles one request at a time.
#[expect(unsafe_code, reason = "makes and frees the worker's libcurl handle")]
fn http_thread(setup: &Setup) {
    // SAFETY: The module's contract; the library is initialized before the thread starts.
    let curl = unsafe { curl::curl_easy_init() };
    native_assert!(!curl.is_null());

    loop {
        let mut requests = lock(&HTTP_REQUESTS);

        /* Wait for a new request. */
        while requests.is_empty() && !exiting() {
            requests = HTTP_CV
                .wait(requests)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if exiting() {
            break;
        }

        let request = requests.pop_front();

        /* Release the lock, as we will take a while to process the request. */
        drop(requests);

        if let Some(request) = request {
            perform(curl, setup, &request);
        }
    }

    // SAFETY: The module's contract; nothing uses the handle after this.
    unsafe { curl::curl_easy_cleanup(curl) };
}

/// The first of `paths` that exists.
fn find(paths: &[&str]) -> Option<CString> {
    paths
        .iter()
        .find(|path| file_exists(path.as_bytes()))
        .map(|path| c_string(path.as_bytes()))
}

/// `NetworkHTTPInitialize`: initialize the HTTP socket handler. `revision` is
/// `GetNetworkRevisionString()`, for the user agent.
#[expect(unsafe_code, reason = "initializes libcurl")]
pub(crate) fn network_http_initialize(revision: &[u8]) {
    // SAFETY: The module's contract; no other thread uses the library yet.
    unsafe { curl::curl_global_init(curl::CURL_GLOBAL_DEFAULT) };

    /* Depending on the Linux distro, certificates can either be in
     * a bundle or a folder, in a wide range of different locations.
     * Try to find what location is used by this OS. */
    let ca_file = find(&CERTIFICATE_FILES);
    let ca_path = if ca_file.is_none() {
        find(&CERTIFICATE_DIRECTORIES)
    } else {
        None
    };
    let name = |path: &Option<CString>| {
        path.as_ref()
            .map_or_else(|| b"none".to_vec(), |path| path.as_bytes().to_vec())
    };
    debug!(net, 3, "Using certificate file: {}", Bytes(&name(&ca_file)));
    debug!(net, 3, "Using certificate path: {}", Bytes(&name(&ca_path)));

    /* Tell the user why HTTPS will not be working. */
    if ca_file.is_none() && ca_path.is_none() {
        debug!(
            net,
            0, "No certificate files or directories found, HTTPS will not work!"
        );
    }

    let setup = Setup {
        ca_file,
        ca_path,
        user_agent: c_string(&format(format_args!("OpenTTD/{}", Bytes(revision)))),
    };
    *lock(&SETUP) = Some(setup.clone());

    HTTP_THREAD_EXIT.store(false, Ordering::SeqCst);
    *lock(&HTTP_THREAD) = start_new_thread("ottd:http", move || http_thread(&setup));
}

/// `NetworkHTTPUninitialize`: uninitialize the HTTP socket handler.
#[expect(unsafe_code, reason = "cleans libcurl up")]
pub(crate) fn network_http_uninitialize() {
    HTTP_THREAD_EXIT.store(true, Ordering::SeqCst);

    /* Ensure the callbacks are handled. This is mostly needed as we send
     * a survey just before close, and that might be pending here. */
    http_receive();

    {
        let _requests = lock(&HTTP_REQUESTS);
        HTTP_CV.notify_one();
    }

    let thread = lock(&HTTP_THREAD).take();
    if let Some(thread) = thread {
        // A panic of the worker aborts the game, so it always ends by returning.
        let _ = thread.join();
    }

    // SAFETY: The module's contract; the worker, the only user of the library, has ended.
    unsafe { curl::curl_global_cleanup() };
}
