/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generates `openttd-kernels`' `table::strings` constants.
//!
//! This is the Rust counterpart of what strgen's `HeaderFileWriter` writes to `table/strings.h`,
//! from the same compiler. The build script writes [`write`]'s text unchanged.

use crate::strgen_tables::{PLURAL_FORMS, max_plural_forms};
use std::fmt::Write as _;

/// What `table/strings.h` holds of a master file.
#[derive(Debug, PartialEq, Eq)]
pub struct MasterStrings {
    /// Each name and ID `HeaderWriter::WriteHeader` writes: in ID order, then
    /// `STR_LAST_STRINGID`.
    pub ids: Vec<(String, usize)>,
    /// `StringData::Version`.
    pub version: u32,
}

/// One documented constant per name of `table/strings.h`.
#[must_use]
pub fn write(strings: &MasterStrings) -> String {
    let mut source = String::new();
    for (name, id) in &strings.ids {
        writeln!(
            source,
            "/// `{name}` of `table/strings.h`.\npub const {name}: StringID = StringID::from_base(0x{id:X});"
        )
        .unwrap_or_default();
    }
    for (name, description, value) in [
        (
            "LANGUAGE_PACK_VERSION",
            "the version hash of the master file's strings",
            format!(
                "0x{:04X}_{:04X}",
                strings.version >> 16,
                strings.version & 0xFFFF
            ),
        ),
        (
            "LANGUAGE_MAX_PLURAL",
            "the number of plural forms",
            PLURAL_FORMS.len().to_string(),
        ),
        (
            "LANGUAGE_MAX_PLURAL_FORMS",
            "the most forms of any plural form",
            max_plural_forms().to_string(),
        ),
        (
            "LANGUAGE_TOTAL_STRINGS",
            "the number of string IDs",
            strings.ids.len().to_string(),
        ),
    ] {
        writeln!(
            source,
            "/// `{name}` of `table/strings.h`: {description}.\npub const {name}: u32 = {value};"
        )
        .unwrap_or_default();
    }
    source
}
