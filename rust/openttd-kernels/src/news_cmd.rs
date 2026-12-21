/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The arguments of the news commands (`news_cmd.h`).

use crate::company_type::CompanyID;
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::news_type::{NewsReference, NewsType};
use crate::script_object::PackCommand;

/// The arguments of `CmdCustomNewsItem`: create a new custom news item.
pub(crate) struct CmdCustomNewsItem<'a> {
    /// `NewsType` of the message.
    pub(crate) r#type: NewsType,
    /// Company this news message is for.
    pub(crate) company: CompanyID,
    /// First reference of the news message.
    pub(crate) reference: NewsReference,
    /// The text of the news message, an `EncodedString`'s bytes.
    pub(crate) text: &'a [u8],
}

impl PackCommand for CmdCustomNewsItem<'_> {
    /// The type, the company, a `std::monostate` reference and an empty text.
    const PACKED_SIZE: usize = 4;
    const HAS_STRINGS: bool = true;

    #[cfg(test)]
    fn packed_size(&self) -> usize {
        2 + self.reference.packed_size() + self.text.len() + 1
    }

    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u8(self.r#type.to_underlying())
            .write_u8(self.company.base());
        self.reference.pack(w);
        w.write_string(self.text);
    }
}

#[cfg(test)]
mod packing_tests {
    use super::*;
    use crate::script_object::{CommandPlan, packed};
    use crate::town_type::TownID;

    /// `CmdCustomNewsItem(flags, NewsType type, CompanyID company, NewsReference reference,
    /// const EncodedString &text)`: the type and company bytes, the reference's index and
    /// value, and the text with its zero, as the network and `ScriptObject::DoPlanned` read
    /// them. A short text stays in the plan's own bytes; a long one moves the whole tuple to
    /// the spill vector.
    #[test]
    fn custom_news_packs_inline_while_it_fits_and_spills_after() {
        let short = CmdCustomNewsItem {
            r#type: NewsType::General,
            company: CompanyID::from_base(0x03),
            reference: NewsReference::Town(TownID::from_base(0x0B0A)),
            text: b"\xEE\x80\x80" as &[u8],
        };
        let expected = [0x0F, 0x03, 5, 0x0A, 0x0B, 0xEE, 0x80, 0x80, 0];
        assert_eq!(packed(&short), expected);
        let mut plan = CommandPlan::new();
        plan.write(&short);
        assert!(plan.spill.is_empty());
        assert_eq!(plan.packed(), expected);

        let text = [b'x'; 40];
        let long = CmdCustomNewsItem {
            r#type: NewsType::Economy,
            company: CompanyID::from_base(0xFF),
            reference: NewsReference::Tile(crate::tile_type::TileIndex::from_base(0x0403_0201)),
            text: &text,
        };
        let mut expected = vec![0x07, 0xFF, 1, 0x01, 0x02, 0x03, 0x04];
        expected.extend_from_slice(&text);
        expected.push(0);
        assert_eq!(packed(&long), expected);
        let mut plan = CommandPlan::new();
        plan.write(&long);
        assert_eq!(plan.size, 0);
        assert_eq!(plan.spill.as_slice(), expected);

        let none = CmdCustomNewsItem {
            r#type: NewsType::Subsidies,
            company: CompanyID::from_base(1),
            reference: NewsReference::None,
            text: b"",
        };
        assert_eq!(packed(&none), [0x0E, 1, 0, 0]);
    }
}
