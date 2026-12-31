/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI functions that shouldn't be here (`gui.h`).

use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{STR_MESSAGE_ESTIMATED_COST, STR_MESSAGE_ESTIMATED_INCOME};
use crate::window_openers::openers;

/// `ShowEstimatedCostOrIncome` (`misc_gui.cpp`): display estimated costs.
///
/// `cost` is the estimated cost (or income if negative), and `x` and `y` the position of the
/// notification window.
pub(crate) fn show_estimated_cost_or_income(cost: i64, x: i32, y: i32) {
    let (msg, cost) = if cost < 0 {
        // `-Money` saturates.
        (STR_MESSAGE_ESTIMATED_INCOME, cost.saturating_neg())
    } else {
        (STR_MESSAGE_ESTIMATED_COST, cost)
    };
    show_error_message(
        &get_encoded_string(msg, &[Integer(cost.cast_unsigned())]),
        &EncodedString::default(),
        WarningLevel::WL_INFO,
        x,
        y,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `ShowGenerateLandscape` (`gui.h`): start with a normal game. It goes with #1517.
pub fn show_generate_landscape() {
    (openers().show_generate_landscape)();
}
