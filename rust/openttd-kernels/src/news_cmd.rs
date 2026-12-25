/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The arguments of the news commands (`news_cmd.h`).

use crate::company_type::CompanyID;
use crate::endian_buffer::command_args;
use crate::news_type::{NewsReference, NewsType};
use crate::strings_type::EncodedStr;

/// The arguments of `CmdCustomNewsItem`: create a new custom news item.
pub(crate) struct CmdCustomNewsItem<'a> {
    /// `NewsType` of the message.
    pub(crate) r#type: NewsType,
    /// Company this news message is for.
    pub(crate) company: CompanyID,
    /// First reference of the news message.
    pub(crate) reference: NewsReference,
    /// The text of the news message.
    pub(crate) text: EncodedStr<'a>,
}

command_args!(CMD_CUSTOM_NEWS_ITEM: for<'a> CmdCustomNewsItem<'a> {
    r#type, company, reference, text,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_object::CommandPlan;
    use crate::town_type::TownID;

    /// A command with a text plans it with its zero. A short text stays in the plan's own
    /// bytes; a long one moves the whole tuple to the spill vector.
    #[test]
    fn a_plan_holds_its_arguments_inline_while_they_fit_and_spills_after() {
        let short = CmdCustomNewsItem {
            r#type: NewsType::General,
            company: CompanyID::from_base(0x03),
            reference: NewsReference::Town(TownID::from_base(0x0B0A)),
            text: EncodedStr(b"\xEE\x80\x80"),
        };
        let expected = [0x0F, 0x03, 5, 0x0A, 0x0B, 0xEE, 0x80, 0x80, 0];
        let mut plan = CommandPlan::new();
        plan.write(&short);
        assert!(plan.spill.is_empty());
        assert_eq!(plan.packed(), expected);

        let text = [b'x'; 40];
        let long = CmdCustomNewsItem {
            r#type: NewsType::Economy,
            company: CompanyID::from_base(0xFF),
            reference: NewsReference::Tile(crate::tile_type::TileIndex::from_base(0x0403_0201)),
            text: EncodedStr(&text),
        };
        let mut expected = vec![0x07, 0xFF, 1, 0x01, 0x02, 0x03, 0x04];
        expected.extend_from_slice(&text);
        expected.push(0);
        let mut plan = CommandPlan::new();
        plan.write(&long);
        assert_eq!(plan.size, 0);
        assert_eq!(plan.spill.as_slice(), expected);
    }
}
