/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Miscellaneous command definitions (`misc_cmd.h`), and `CmdMoneyCheat` (`misc_cmd.cpp`).

use crate::command::PostedCommand;
use crate::command_type::{CommandCost, DoCommandFlags};
use crate::economy_type::ExpensesType;

/// `LoanCommand`: how a loan command reads its amount.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoanCommand(u8);
crate::enum_type::impl_underlying!(LoanCommand, u8);
impl LoanCommand {
    /// One `LOAN_INTERVAL`.
    pub const Interval: Self = Self(0);
    /// As much as possible.
    pub const Max: Self = Self(1);
    /// The amount the command gives.
    pub const Amount: Self = Self(2);
}

/// Arguments of `CmdMoneyCheat`, in command order.
#[derive(Clone, Copy, Debug)]
pub struct CmdMoneyCheat {
    /// The amount of money to receive (if positive), or spend (if negative).
    pub amount: i64,
}

crate::endian_buffer::command_args!(CMD_MONEY_CHEAT: CmdMoneyCheat { amount });

impl PostedCommand for CmdMoneyCheat {
    fn proc(&self, out: &mut CommandCost, flags: DoCommandFlags) -> Self::Results {
        cmd_money_cheat(out, flags, *self);
    }
}

/// `CmdMoneyCheat`: change the financial flow of your company.
fn cmd_money_cheat(out: &mut CommandCost, _flags: DoCommandFlags, args: CmdMoneyCheat) {
    out.expense_money(ExpensesType::EXPENSES_OTHER, args.amount.saturating_neg());
}
