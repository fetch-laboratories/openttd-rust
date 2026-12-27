/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The order of engines by power for the running cost.

use super::engine_power_vs_running_cost_sorter;
use openttd_kernels::gui_api::{
    EngineDisplayFlags, EngineID, GUIEngineListItem, Train, install_trains,
};

/// `EnginePowerVsRunningCostSorter` where a running cost or a quotient is 0, which no list of
/// the scenarios tells apart. An engine that costs nothing to run comes first in ascending
/// order, though it is said to have the higher value.
#[test]
fn engines_without_running_cost_or_power_have_an_order_of_their_own() {
    let train = |power, running_cost| Train {
        power,
        running_cost,
    };
    install_trains(&[
        train(100, 0),
        train(100, 10),
        train(100, 0),
        train(50, 0),
        train(0, 40),
        train(0, 90),
    ]);
    let item = |id| {
        let id = EngineID::from_base(id);
        GUIEngineListItem::new(id, EngineID::Invalid, EngineDisplayFlags::EMPTY, 0)
    };
    // Two engines, and whether the first comes before the second and the second before the
    // first, with `_engine_sort_direction` false. With true it is the other way round.
    for (a, b, before, after) in [
        (0, 1, true, false), // One without running cost.
        (0, 2, true, false), // Both, with equal power: by number.
        (0, 3, false, true), // Both, with different power.
        (4, 5, false, true), // Wagons without power: by running cost, the other way round.
    ] {
        let sorter = engine_power_vs_running_cost_sorter;
        let (a, b) = (item(a), item(b));
        let ascending = [sorter(a, b, false), sorter(b, a, false)];
        assert_eq!(ascending, [before, after], "{a:?}, {b:?}");
        let descending = [sorter(a, b, true), sorter(b, a, true)];
        assert_eq!(descending, [after, before], "{a:?}, {b:?}, reversed");
    }
}
