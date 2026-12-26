/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/http_shared.h`: shared functions for implementations of HTTP requests.
//!
//! Safety contract: a request's callback runs on the game's thread only. Another thread, the
//! worker of `http_curl.rs` or one of `WinHTTP`, only adds to the queue, waits for it, reads
//! `cancelled` or frees the callback, which holds nothing bound to a thread.

use crate::debug::lock;
use crate::http::HttpCallback;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// `HTTPThreadSafeCallback::Callback`: entries on the queue for later handling.
enum Item {
    /// `OnFailure`.
    Failure,
    /// `OnReceiveData`.
    Data(Option<Vec<u8>>),
}

/// `HTTPThreadSafeCallback`: converts a `HttpCallback` to a thread-safe variant.
pub(crate) struct HttpThreadSafeCallback {
    /// Whether the game has asked to cancel the transfer.
    pub(crate) cancelled: AtomicBool,
    /// The callback to send data back on.
    callback: Box<dyn HttpCallback>,
    /// Queue of data to send back.
    queue: Mutex<Vec<Item>>,
    /// Condition variable to wait for the queue to be empty.
    queue_cv: Condvar,
}

// SAFETY: The module's contract: other threads call none of the callback's functions.
#[expect(unsafe_code, reason = "the callback's functions stay on one thread")]
unsafe impl Send for HttpThreadSafeCallback {}
// SAFETY: As above.
#[expect(unsafe_code, reason = "the callback's functions stay on one thread")]
unsafe impl Sync for HttpThreadSafeCallback {}

impl HttpThreadSafeCallback {
    fn new(callback: Box<dyn HttpCallback>) -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            callback,
            queue: Mutex::new(Vec::new()),
            queue_cv: Condvar::new(),
        }
    }

    /// `OnFailure`: similar to `HttpCallback::on_failure`, but thread-safe.
    pub(crate) fn on_failure(&self) {
        lock(&self.queue).push(Item::Failure);
    }

    /// `OnReceiveData`: similar to `HttpCallback::on_receive_data`, but thread-safe.
    pub(crate) fn on_receive_data(&self, data: Option<Vec<u8>>) {
        lock(&self.queue).push(Item::Data(data));
    }

    /// `HandleQueue`: process everything on the queue. Should be called from the game thread.
    fn handle_queue(&self) {
        self.cancelled
            .store(self.callback.is_cancelled(), Ordering::SeqCst);

        // The lock is held while the callbacks run: a worker that waits for the empty queue
        // starts the next request only after the game has handled this one.
        let mut queue = lock(&self.queue);

        for item in queue.drain(..) {
            match item {
                Item::Failure => self.callback.on_failure(),
                Item::Data(data) => self.callback.on_receive_data(data.as_deref()),
            }
        }

        self.queue_cv.notify_all();
    }

    /// `WaitTillEmptyOrCondition`: wait till the queue is dequeued, or a condition is met.
    #[cfg(any(not(windows), test))]
    pub(crate) fn wait_till_empty_or_condition(&self, condition: impl Fn() -> bool) {
        let mut queue = lock(&self.queue);

        while !(queue.is_empty() || condition()) {
            queue = self
                .queue_cv
                .wait(queue)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// `IsQueueEmpty`: check if the queue is empty.
    #[cfg(any(windows, test))]
    pub(crate) fn is_queue_empty(&self) -> bool {
        lock(&self.queue).is_empty()
    }
}

/// `_http_callbacks` and `_new_http_callbacks`: the callback of each request, whose queue
/// [`HttpCallbacks::handle_queues`] processes.
pub(crate) struct HttpCallbacks {
    callbacks: Mutex<Vec<Arc<HttpThreadSafeCallback>>>,
    new_callbacks: Mutex<Vec<Arc<HttpThreadSafeCallback>>>,
}

impl HttpCallbacks {
    pub(crate) const fn new() -> Self {
        Self {
            callbacks: Mutex::new(Vec::new()),
            new_callbacks: Mutex::new(Vec::new()),
        }
    }

    /// Add the callback of a new request.
    pub(crate) fn add(&self, callback: Box<dyn HttpCallback>) -> Arc<HttpThreadSafeCallback> {
        let callback = Arc::new(HttpThreadSafeCallback::new(callback));
        lock(&self.new_callbacks).push(Arc::clone(&callback));
        callback
    }

    /// Remove the callback of a request that is done.
    pub(crate) fn remove(&self, callback: &Arc<HttpThreadSafeCallback>) {
        lock(&self.callbacks).retain(|other| !Arc::ptr_eq(other, callback));
    }

    /// Process the queue of each callback.
    pub(crate) fn handle_queues(&self) {
        let mut callbacks = lock(&self.callbacks);

        /* We delay adding new callbacks, as HandleQueue() below might add a new callback. */
        callbacks.append(&mut lock(&self.new_callbacks));

        for callback in callbacks.iter() {
            callback.handle_queue();
        }
    }
}

#[cfg(test)]
mod tests;
