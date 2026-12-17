/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_config.hpp`'s `ScriptConfigItem`: info about a single script setting, held in a
//! script's info record and read in place by the native configuration and its GUI.

use crate::industrytype::NativeVec;

/// `ScriptConfigFlag : uint8_t`: flags for script settings.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptConfigFlag(u8);
impl ScriptConfigFlag {
    /// This value is a boolean (either 0 (false) or 1 (true) ).
    pub const BOOLEAN: Self = Self(1);
}

/// `ScriptConfigFlags`: `EnumBitSet<ScriptConfigFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptConfigFlags(u8);
crate::strong_typedef_type::impl_base!(ScriptConfigFlags, u8; #[cfg(test)] from_base);
impl ScriptConfigFlags {
    /// `BaseBitSet::Test`.
    #[must_use]
    pub const fn test(self, flag: ScriptConfigFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, flag.0)
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// One entry of `ScriptConfigItem::labels`, the `LabelMapping` from a setting's value to
    /// its text. The labels are kept ordered by value, as the map iterates.
    "OpenTTDScriptConfigLabel" ["script_info"] => pub struct ScriptConfigLabel {
        /// The setting's value.
        pub value: i32,
        /// The text label for the value.
        pub text: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `ScriptConfigItem`: info about a single script setting.
    "OpenTTDScriptConfigItem" ["script_info"] => pub struct ScriptConfigItem {
        /// The name of the configuration setting.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// The description of the configuration setting.
        pub description: NativeVec<u8> => "RustVector<uint8_t>",
        /// The minimal value this configuration setting can have.
        pub min_value: i32,
        /// The maximal value this configuration setting can have.
        pub max_value: i32,
        /// The default value of this configuration setting.
        pub default_value: i32,
        /// The step size in the gui.
        pub step_size: i32,
        /// Flags for the configuration setting.
        pub flags: ScriptConfigFlags,
        /// Text labels for the integer values.
        pub labels: NativeVec<ScriptConfigLabel> => "RustVector<OpenTTDScriptConfigLabel>",
        /// True if all values have a label.
        pub complete_labels: bool,
    }
}

impl ScriptConfigItem {
    /// `LabelMapping::find(value)`: the label of `value`, if it has one.
    #[must_use]
    pub fn label(&self, value: i32) -> Option<&ScriptConfigLabel> {
        self.labels
            .binary_search_by_key(&value, |label| label.value)
            .ok()
            .map(|index| &self.labels[index])
    }
    /// `labels[value] = text`: insert the label of `value`, or replace its text.
    pub fn set_label(&mut self, value: i32, text: &[u8]) {
        let text = NativeVec::from_vec(text.to_vec());
        match self
            .labels
            .binary_search_by_key(&value, |label| label.value)
        {
            Ok(index) => self.labels[index].text = text,
            Err(index) => self.labels.insert(index, ScriptConfigLabel { value, text }),
        }
    }
}
