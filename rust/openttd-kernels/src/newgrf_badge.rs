/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_badge.h`'s `Badge` and `GetBadge`. The badges are C++ records the shared table
//! reaches, elements of `_badges.specs`: a badge `GetBadge` returns is live until the badges
//! are reset or `GetOrCreateBadge` grows the vector, and no caller keeps one across either.
use crate::newgrf_badge_type::BadgeID;
use crate::services::Services as Shared;
use crate::strings_type::StringID;

/// `Badge`, stored in C++. Opaque to Rust.
#[repr(C)]
pub struct Badge {
    _private: [u8; 0],
}

/// A badge `GetBadge` returned.
#[derive(Clone, Copy)]
pub(crate) struct BadgeRef<'a> {
    shared: &'a Shared,
    badge: *mut Badge,
}

impl BadgeRef<'_> {
    /// `Badge::name`: short name.
    pub(crate) fn set_name(self, name: StringID) {
        (self.shared.badge_set_name)(self.badge, name.0);
    }
}

/// `GetBadge`: get a badge if it exists. The result is null for an unknown index, which the
/// original's callers that found the index in a file's badge map dereference untested.
pub(crate) fn get_badge(shared: &Shared, index: BadgeID) -> BadgeRef<'_> {
    BadgeRef {
        shared,
        badge: (shared.get_badge)(index.0),
    }
}
