/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The news commands (`news_cmd.h`): `CmdCustomNewsItem` (`news_gui.cpp`).

use crate::base_station_base::Station;
use crate::command::PostedCommand;
use crate::command_type::{CommandCost, DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::command_args;
use crate::industry::INDUSTRY_POOL;
use crate::map_func::World;
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlags, NewsReference, NewsStyle, NewsType};
use crate::services::Services;
use crate::strings_type::{EncodedStr, EncodedString};
use crate::town::TOWN_POOL;

/// The arguments of `CmdCustomNewsItem`: create a new custom news item.
#[derive(Clone, Copy)]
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

impl PostedCommand for CmdCustomNewsItem<'_> {
    fn proc(&self, out: &mut CommandCost, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_custom_news_item(
            crate::command_post::shared(),
            flags,
            *self,
        ));
    }
}

/// `IsValidNewsReference`: check if the reference of a news item is valid, i.e. whether what
/// it names exists.
fn is_valid_news_reference(shared: &Services, reference: NewsReference) -> bool {
    match reference {
        NewsReference::None => true,
        NewsReference::Tile(t) => World::new(shared).is_valid_tile(t),
        NewsReference::Vehicle(v) => {
            crate::orders::vehicle_get_if_valid(v, crate::command_post::vehicles().orders).is_some()
        }
        NewsReference::Station(s) => Station::is_valid_id(shared, s),
        NewsReference::Industry(i) => INDUSTRY_POOL.get_if_valid(i).is_some(),
        NewsReference::Town(t) => TOWN_POOL.get_if_valid(t).is_some(),
        NewsReference::Engine(e) => {
            crate::engine_capabilities::is_valid_id(crate::command_post::vehicles().vehicles, e)
        }
    }
}

/// `CmdCustomNewsItem`: create a new custom news item. Returns false for `CMD_ERROR`.
fn cmd_custom_news_item(
    shared: &Services,
    flags: DoCommandFlags,
    args: CmdCustomNewsItem<'_>,
) -> bool {
    let CmdCustomNewsItem {
        r#type,
        company,
        reference,
        text,
    } = args;
    if current_company() != Owner::OWNER_DEITY {
        return false;
    }

    if company != Owner::INVALID_OWNER && !crate::company_base::is_valid_id(shared, company) {
        return false;
    }
    if r#type >= NewsType::End {
        return false;
    }
    if text.0.is_empty() {
        return false;
    }

    if !is_valid_news_reference(shared, reference) {
        return false;
    }

    if company != Owner::INVALID_OWNER && company != CompanyID::from_base((shared.local_company)())
    {
        return true;
    }

    if flags.test(DoCommandFlag::Execute) {
        let headline = EncodedString::from_encoded(text.0.to_vec());
        add_news_item(AddNewsItemArgs {
            ref1: reference,
            ..AddNewsItemArgs::new(headline, r#type, NewsStyle::Normal, NewsFlags::default())
        });
    }

    true
}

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
