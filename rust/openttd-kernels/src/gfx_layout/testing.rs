/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Test-only: what a test sees of the resets of the text layout.

use crate::gfx_type::FontSize;
use std::sync::OnceLock;

static OBSERVER: OnceLock<fn(FontSize)> = OnceLock::new();

/// Have every reset of a font size call `observer`, after the lines have gone.
pub(crate) fn observe_resets(observer: fn(FontSize)) {
    OBSERVER.get_or_init(|| observer);
}

pub(super) fn observe_reset(size: FontSize) {
    if let Some(observer) = OBSERVER.get() {
        observer(size);
    }
}

/// The number of paragraphs in the line cache.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "a borrow of the static of the test's own process"
)]
pub(crate) fn cached_paragraphs() -> usize {
    // SAFETY: Each test has its own process, and nothing lays out a text now.
    unsafe { &*super::LINECACHE.get() }
        .as_ref()
        .map_or(0, crate::lrucache::LRUCache::len)
}
