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
