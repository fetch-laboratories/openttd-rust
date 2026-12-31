/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `rev.h`: the revision dependent variables. The build writes their values into the generated
//! `rev.cpp`, which C++ compiles; the shared table's `revision` returns the one record of them,
//! constant for the process.

use crate::bitmath_func::has_bit;
use crate::services::{ByteSpan, Services};

crate::abi::shared_records! {
    fn abi_record;
    /// The variables of `rev.h` that Rust reads.
    "OpenTTDRevision" ["rev"] => pub struct RevisionVariables {
        /// `_openttd_build_date`: the date of the build.
        pub build_date: ByteSpan => "OpenTTDByteSpan",
        /// `_openttd_content_version`: the version of the content that the online content fits.
        pub content_version: ByteSpan => "OpenTTDByteSpan",
        /// `_openttd_newgrf_version`: the `NewGRF` revision of `OpenTTD`.
        pub newgrf_version: u32,
        /// `_openttd_revision`: the text version of `OpenTTD`'s revision.
        pub revision: ByteSpan => "OpenTTDByteSpan",
        /// `_openttd_revision_hash`: the git revision hash of this version.
        pub revision_hash: ByteSpan => "OpenTTDByteSpan",
        /// `_openttd_revision_modified`: 0 means no modification, 1 is for unknown state
        /// (compiling from sources without any version control software) and 2 is for modified
        /// revision.
        pub revision_modified: u8,
        /// `_openttd_revision_year`: the year of the revision, for the copyright.
        pub revision_year: ByteSpan => "OpenTTDByteSpan",
        /// `_openttd_revision_tagged`: non-zero if this is a tagged version, whose `revision` is the
        /// name of the tag.
        pub revision_tagged: u8,
    }
}

/// The running game's revision.
#[expect(
    unsafe_code,
    reason = "a reference to the process-lifetime revision record"
)]
pub(crate) fn revision(s: &Services) -> &'static RevisionVariables {
    // SAFETY: The shared table's contract: the slot returns a constant that lives for the
    // process.
    unsafe { &*(s.revision)() }
}

/// `_openttd_revision`: the text version of `OpenTTD`'s revision.
#[must_use]
pub fn openttd_revision() -> &'static [u8] {
    revision(crate::services_assert::shared()).revision()
}

/// `_openttd_revision_year`: the year of the revision, for the copyright.
#[expect(unsafe_code, reason = "the bytes of a process-lifetime constant")]
#[must_use]
pub fn openttd_revision_year() -> &'static [u8] {
    // SAFETY: The span names a string constant that lives for the process.
    unsafe {
        revision(crate::services_assert::shared())
            .revision_year
            .bytes()
    }
}

impl RevisionVariables {
    /// `_openttd_revision`.
    #[expect(unsafe_code, reason = "the bytes of a process-lifetime constant")]
    pub(crate) fn revision(&self) -> &'static [u8] {
        // SAFETY: The span names a string constant that lives for the process.
        unsafe { self.revision.bytes() }
    }

    /// `_openttd_revision_hash`.
    #[expect(unsafe_code, reason = "the bytes of a process-lifetime constant")]
    pub(crate) fn revision_hash(&self) -> &'static [u8] {
        // SAFETY: As `revision`.
        unsafe { self.revision_hash.bytes() }
    }

    /// `_openttd_build_date`.
    #[expect(unsafe_code, reason = "the bytes of a process-lifetime constant")]
    pub(crate) fn build_date(&self) -> &'static [u8] {
        // SAFETY: As `revision`.
        unsafe { self.build_date.bytes() }
    }

    /// `_openttd_content_version`.
    #[expect(unsafe_code, reason = "the bytes of a process-lifetime constant")]
    pub(crate) fn content_version(&self) -> &'static [u8] {
        // SAFETY: As `revision`.
        unsafe { self.content_version.bytes() }
    }

    /// `IsReleasedVersion`: is this version a release version?
    pub(crate) fn is_released_version(&self) -> bool {
        has_bit(self.newgrf_version, 19)
    }
}

/// `IsReleasedVersion`: is this version a release version?
#[must_use]
pub fn is_released_version() -> bool {
    revision(crate::services_assert::shared()).is_released_version()
}
