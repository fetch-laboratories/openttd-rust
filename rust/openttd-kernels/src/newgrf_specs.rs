/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! A spec's badge list as the native leaves see it: `BadgeList`, the native vector a
//! leaf assigns, and `BadgeSpan`, a borrow of badge IDs for one synchronous leaf.

/// C++ `std::vector<BadgeID>`, a spec's `badges`.
#[repr(C)]
pub struct BadgeList {
    _opaque: [u8; 0],
}

crate::abi::shared_records! {
    fn abi_record;
    /// Borrowed badge IDs; native storage remains live for one synchronous leaf.
    #[derive(Clone, Copy)]
    "OpenTTDBadgeSpan" ["probe"] => pub struct BadgeSpan {
        pub data: *const u32 => "const BadgeID *",
        pub len: usize,
    }
}
impl BadgeSpan {
    /// `GetBadgeVariableResult(grffile, badges, parameter)`.
    pub(crate) fn get_badge_variable_result(
        self,
        grffile: crate::newgrf::GRFFileRef<'_>,
        parameter: u32,
    ) -> u32 {
        self.with_ids(|ids| crate::newgrf_badge::get_badge_variable_result(grffile, ids, parameter))
    }

    /// `std::ranges::find(badges, index) != std::end(badges)`: whether the span holds `index`.
    pub(crate) fn contains(self, index: crate::newgrf_badge_type::BadgeID) -> bool {
        self.with_ids(|ids| ids.contains(&index))
    }

    /// `AppendCopyableBadgeList(dst, badges, feature)`: append the span's copyable badges that
    /// `dst`, a Rust-owned list, lacks.
    pub(crate) fn append_copyable_to(
        self,
        dst: &mut Vec<crate::newgrf_badge_type::BadgeID>,
        feature: crate::newgrf::GrfSpecFeature,
    ) {
        self.with_ids(|ids| crate::newgrf_badge::append_copyable_badge_list(dst, ids, feature));
    }

    /// Run `f` over the badge IDs the span borrows. Each caller is an operation of this type
    /// whose `f` neither writes a native badge vector nor calls anything that could.
    #[expect(unsafe_code, reason = "the live native badge vector the span borrows")]
    fn with_ids<R>(self, f: impl FnOnce(&[crate::newgrf_badge_type::BadgeID]) -> R) -> R {
        // SAFETY: The span borrows `len` live badge IDs for this synchronous call, and `f`
        // writes no badge vector.
        f(unsafe {
            crate::game_state::ffi_slice(
                self.data.cast::<crate::newgrf_badge_type::BadgeID>(),
                self.len,
            )
        })
    }
}
