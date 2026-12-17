/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_badge.h`'s `Badge` and `GetBadge`. The badges are C++ records the shared table
//! reaches, elements of `_badges.specs`: a badge `GetBadge` returns is live until the badges
//! are reset or `GetOrCreateBadge` grows the vector, and no caller keeps one across either.
use crate::newgrf::{GRFFile, GrfSpecFeature};
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_spritegroup::SpriteGroup;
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
    /// `Badge::flags = static_cast<BadgeFlags>(flags)`, the cast truncating to the set's
    /// storage.
    pub(crate) fn set_flags(self, flags: u32) {
        (self.shared.badge_set_flags)(self.badge, flags);
    }

    /// `Badge::name`: short name.
    pub(crate) fn set_name(self, name: StringID) {
        (self.shared.badge_set_name)(self.badge, name.base());
    }

    /// `Badge::grf_prop.SetSpriteGroup(feature, group)`.
    pub(crate) fn set_sprite_group(self, feature: GrfSpecFeature, group: *const SpriteGroup) {
        (self.shared.badge_set_sprite_group)(self.badge, feature.to_underlying(), group);
    }

    /// `Badge::grf_prop.SetGRFFile(grffile)`.
    pub(crate) fn set_grf_file(self, grffile: *const GRFFile) {
        (self.shared.badge_set_grf_file)(self.badge, grffile);
    }

    /// Store `Badge::grf_prop.local_id`.
    pub(crate) fn set_local_id(self, local_id: u16) {
        (self.shared.badge_set_local_id)(self.badge, local_id);
    }
}

/// `GetBadge`: get a badge if it exists. The result is null for an unknown index, which the
/// original's callers that found the index in a file's badge map dereference untested.
pub(crate) fn get_badge(shared: &Shared, index: BadgeID) -> BadgeRef<'_> {
    BadgeRef {
        shared,
        badge: (shared.get_badge)(index.base()),
    }
}

/// `GetOrCreateBadge(label).index`: the index of the badge with `label`, created if absent.
/// It may grow `_badges.specs`, which ends the life of every badge `GetBadge` returned.
pub(crate) fn get_or_create_badge(shared: &Shared, label: &[u8]) -> BadgeID {
    BadgeID::from_base((shared.get_or_create_badge)(label.as_ptr(), label.len()))
}

/// `MarkBadgeSeen`: mark a badge as seen (used) by a feature.
pub(crate) fn mark_badge_seen(shared: &Shared, index: BadgeID, feature: GrfSpecFeature) {
    (shared.mark_badge_seen)(index.base(), feature.to_underlying());
}
