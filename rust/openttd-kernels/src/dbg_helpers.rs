/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Helpers for outputting debug information (`misc/dbg_helpers.h` and `.cpp`).
//!
//! `DumpTarget` knows each dumped object by its type and an identity the
//! dumped value supplies in place of its address: the item's index for a node
//! or its key, the segment reference for a segment or its key. The map of
//! known names is only looked up, never iterated.
use crate::direction_type::DiagDirection;
use crate::map_func::Map;
use crate::signal_type::SignalType;
use crate::tile_type::TileIndex;
use crate::track_type::Trackdir;
use std::any::TypeId;
use std::collections::HashMap;
use std::fmt::{Display, Write};

/// `ItemAt`: helper template function that returns item of array at given
/// index or `t_unk` when index is out of bounds.
pub(crate) fn item_at<'a>(idx: usize, t: &[&'a str], t_unk: &'a str) -> &'a str {
    if idx >= t.len() {
        return t_unk;
    }
    t[idx]
}

/// `ItemAt`: helper template function that returns item of array at given
/// index or `t_inv` when index == `idx_inv` or `t_unk` when index is out of
/// bounds.
pub(crate) fn item_at_inv<'a>(
    idx: usize,
    t: &[&'a str],
    t_unk: &'a str,
    idx_inv: usize,
    t_inv: &'a str,
) -> &'a str {
    if idx == idx_inv {
        return t_inv;
    }
    item_at(idx, t, t_unk)
}

/// The operations of an `EnumBitSet` that `ComposeName` calls, by the index of
/// the enumerator.
pub(crate) trait EnumBitSet: Copy {
    /// `base() == 0`.
    fn is_empty(self) -> bool;
    /// `Test(static_cast<E::EnumType>(i))`.
    fn test_index(self, i: u8) -> bool;
    /// `Reset(static_cast<E::EnumType>(i))`.
    fn reset_index(&mut self, i: u8);
}

/// `ComposeName` of an `EnumBitSet`: helper template function that returns
/// compound bitfield name that is concatenation of names of each set bit in
/// the given value or `unknown_name` when index is out of bounds.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's static_cast<E::EnumType>(i) of a name's index"
)]
pub(crate) fn compose_name<E: EnumBitSet>(
    mut value: E,
    names: &[&str],
    unknown_name: &str,
) -> String {
    let mut out = String::new();
    if value.is_empty() {
        out.push_str("<none>");
    } else {
        for (i, name) in names.iter().enumerate() {
            if !value.test_index(i as u8) {
                continue;
            }
            out.push_str(if out.is_empty() { "" } else { "+" });
            out.push_str(name);
            value.reset_index(i as u8);
        }
        if !value.is_empty() {
            out.push_str(if out.is_empty() { "" } else { "+" });
            out.push_str(unknown_name);
        }
    }
    out
}

/// A value that `ValueStr` writes: `DumpTarget::WriteEnumT`'s argument.
pub(crate) trait ValueStr {
    /// `ValueStr`.
    fn value_str(self) -> String;
}

/// Trackdir & `TrackdirBits` short names.
const TRACKDIR_NAMES: [&str; 16] = [
    "NE", "SE", "UE", "LE", "LS", "RS", "rne", "rse", "SW", "NW", "UW", "LW", "LN", "RN", "rsw",
    "rnw",
];

/// Return name of given Trackdir.
impl ValueStr for Trackdir {
    fn value_str(self) -> String {
        format!(
            "{} ({})",
            self.to_underlying(),
            item_at_inv(
                usize::from(self.to_underlying()),
                &TRACKDIR_NAMES,
                "UNK",
                usize::from(Trackdir::INVALID_TRACKDIR.to_underlying()),
                "INV"
            )
        )
    }
}

/// `DiagDirection` short names.
const DIAGDIR_NAMES: [&str; 4] = ["NE", "SE", "SW", "NW"];

/// Return name of given `DiagDirection`.
impl ValueStr for DiagDirection {
    fn value_str(self) -> String {
        format!(
            "{} ({})",
            self.to_underlying(),
            item_at_inv(
                usize::from(self.to_underlying()),
                &DIAGDIR_NAMES,
                "UNK",
                usize::from(DiagDirection::INVALID_DIAGDIR.to_underlying()),
                "INV"
            )
        )
    }
}

/// `SignalType` short names.
const SIGNAL_TYPE_NAMES: [&str; 6] = ["NORMAL", "ENTRY", "EXIT", "COMBO", "PBS", "NOENTRY"];

/// Return name of given `SignalType`.
impl ValueStr for SignalType {
    fn value_str(self) -> String {
        format!(
            "{} ({})",
            self.to_underlying(),
            item_at(usize::from(self.to_underlying()), &SIGNAL_TYPE_NAMES, "UNK")
        )
    }
}

/// `TileStr`: translate `TileIndex` into string.
pub(crate) fn tile_str(map: Map, tile: TileIndex) -> String {
    format!(
        "0x{:04X} ({}, {})",
        tile.base(),
        map.tile_x(tile),
        map.tile_y(tile)
    )
}

/// `DumpTarget::KnownStructKey`: used as a key into map of known object
/// instances, the dumped type's identity and the object's in place of its
/// address.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct KnownStructKey {
    type_id: TypeId,
    identity: usize,
}

/// `DumpTarget`: class that represents the dump-into-string target.
pub(crate) struct DumpTarget {
    /// The output string.
    pub(crate) out: String,
    /// Current indent/nesting level.
    indent: usize,
    /// Here we will track the current structure name.
    cur_struct: Vec<String>,
    /// Map of known object instances and their structured names.
    known_names: HashMap<KnownStructKey, String>,
    /// The map `TileStr` reads `TileX` and `TileY` of.
    map: Map,
}

impl DumpTarget {
    /// `DumpTarget()`, over the game's map.
    pub(crate) fn new(map: Map) -> Self {
        Self {
            out: String::new(),
            indent: 0,
            cur_struct: Vec::new(),
            known_names: HashMap::new(),
            map,
        }
    }

    /// `GetCurrentStructName`: return structured name of the current class/structure.
    pub(crate) fn get_current_struct_name(&self) -> String {
        let mut out = String::new();
        if let Some(top) = self.cur_struct.last() {
            /* we are inside some named struct, return its name */
            out.clone_from(top);
        }
        out
    }

    /// `FindKnownName`: find the given instance in our anti-recursion
    /// repository.
    pub(crate) fn find_known_name(&self, key: KnownStructKey) -> Option<&str> {
        /* we have found it */
        self.known_names.get(&key).map(String::as_str)
    }

    /// `WriteIndent`: write some leading spaces into the output.
    pub(crate) fn write_indent(&mut self) {
        let num_spaces = 2 * self.indent;
        if num_spaces > 0 {
            self.out.extend(std::iter::repeat_n(' ', num_spaces));
        }
    }

    /// `WriteValue`: write 'name = value' with indent and new-line.
    pub(crate) fn write_value(&mut self, name: &str, value: impl Display) {
        self.write_indent();
        // Writing into a `String` cannot fail.
        let _ = writeln!(self.out, "{name} = {value}");
    }

    /// `WriteTile`: write name & `TileIndex` to the output.
    pub(crate) fn write_tile(&mut self, name: &str, tile: TileIndex) {
        self.write_indent();
        let _ = writeln!(self.out, "{name} = {}", tile_str(self.map, tile));
    }

    /// `WriteEnumT`: dump given enum value (as a number and as named value).
    pub(crate) fn write_enum_t(&mut self, name: &str, e: impl ValueStr) {
        self.write_value(name, e.value_str());
    }

    /// `BeginStruct`: open new structure (one level deeper than the current one)
    /// 'name = {<LF>'.
    pub(crate) fn begin_struct(&mut self, key: KnownStructKey, name: &str) {
        /* make composite name */
        let mut cur_name = self.get_current_struct_name();
        if !cur_name.is_empty() {
            /* add name delimiter (we use structured names) */
            cur_name.push('.');
        }
        cur_name.push_str(name);

        /* put the name onto stack (as current struct name) */
        self.cur_struct.push(cur_name.clone());

        /* put it also to the map of known structures */
        self.known_names.entry(key).or_insert(cur_name);

        self.write_indent();
        let _ = writeln!(self.out, "{name} = {{");
        self.indent += 1;
    }

    /// `EndStruct`: close structure '}<LF>'.
    pub(crate) fn end_struct(&mut self) {
        self.indent -= 1;
        self.write_indent();
        self.out.push_str("}\n");

        /* remove current struct name from the stack */
        self.cur_struct.pop();
    }

    /// `WriteStructT`: dump nested object (or only its name if this instance
    /// is already known). `s` is the object's identity, `None` for a null
    /// pointer, and `dump` its `Dump`.
    pub(crate) fn write_struct_t<S: 'static>(
        &mut self,
        name: &str,
        s: Option<usize>,
        dump: impl FnOnce(&mut Self),
    ) {
        let Some(identity) = s else {
            /* No need to dump nullptr struct. */
            self.write_value(name, "<null>");
            return;
        };
        let key = KnownStructKey {
            type_id: TypeId::of::<S>(),
            identity,
        };
        if let Some(known_as) = self.find_known_name(key) {
            /* We already know this one, no need to dump it. */
            let known_as_str = format!("known_as.{known_as}");
            self.write_value(name, known_as_str);
        } else {
            /* Still unknown, dump it */
            self.begin_struct(key, name);
            dump(self);
            self.end_struct();
        }
    }

    /// `WriteStructT` of a `std::deque<S>`: dump nested object (or only its
    /// name if this instance is already known), whose `num_items` items
    /// `item` writes, each by its own `WriteStructT`.
    pub(crate) fn write_struct_t_deque<S: 'static>(
        &mut self,
        name: &str,
        s: Option<usize>,
        num_items: usize,
        mut item: impl FnMut(&mut Self, &str, usize),
    ) {
        self.write_struct_t::<Vec<S>>(name, s, |dmp| {
            dmp.write_value("num_items", num_items);
            for i in 0..num_items {
                item(dmp, &format!("item[{i}]"), i);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{ValueStr, tile_str};
    use crate::direction_type::DiagDirection;
    use crate::map_func::Map;
    use crate::signal_type::SignalType;
    use crate::tile_type::TileIndex;
    use crate::track_type::Trackdir;
    use crate::yapf_type::EndSegmentReasons;

    /// Each `ValueStr` at a named value, at its invalid value where it has
    /// one, past its names, and for the reasons empty and with unnamed bits;
    /// then `TileStr` on the 64 by 64 map, the invalid tile included.
    #[test]
    fn value_str_and_tile_str_write_the_original_names() {
        let oracle = crate::oracle::parse(include_str!("yapf_base/oracle.txt"));
        let mut names = Vec::new();
        for td in [0_u8, 7, 8, 15, 16, 254, 255] {
            names.push((
                format!("trackdir {td}"),
                Trackdir::from_underlying(td).value_str(),
            ));
        }
        for dd in [0_u8, 3, 4, 255] {
            names.push((
                format!("diagdir {dd}"),
                DiagDirection::from_underlying(dd).value_str(),
            ));
        }
        for t in [0_u8, 5, 6, 255] {
            names.push((
                format!("signal {t}"),
                SignalType::from_underlying(t).value_str(),
            ));
        }
        for reasons in [0x0000_u16, 0x0001, 0x0180, 0x1FFF, 0x2000, 0x8021, 0xFFFF] {
            names.push((
                format!("reasons {reasons:#06x}"),
                EndSegmentReasons::from_base(reasons).value_str(),
            ));
        }
        for tile in [0_u32, 65, 4095, u32::MAX] {
            names.push((
                format!("tile {tile}"),
                tile_str(Map::from_log_x(6), TileIndex::from_base(tile)),
            ));
        }
        crate::oracle::check(&oracle, "names", names);
    }
}
