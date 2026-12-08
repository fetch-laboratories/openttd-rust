/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `timer/timer_game_tick.h`: the types of `TimerGameTick` and the constants of the class
//! `Ticks`, which this module stands for. `TimerGameTick`'s counter and timer manager are C++.

use crate::gfx_type::MILLISECONDS_PER_TICK;

/// `TimerGameTick::Ticks`: the type to store ticks in.
pub type Ticks = i32;
/// `TimerGameTick::TickCounter`: the type that the tick counter is stored in.
pub type TickCounter = u64;

/// Representation of an invalid number of ticks.
pub const INVALID_TICKS: Ticks = -1;

/// 1 day is 74 ticks; `TimerGameCalendar::date_fract` used to be `uint16_t` and incremented by
/// 885. On an overflow the new day begun and 65535 / 885 = 74. 1 tick is approximately 27 ms.
/// 1 day is thus about 2 seconds (74 * 27 = 1998) on a machine that can run `OpenTTD` normally.
///
/// Ticks per day.
pub const DAY_TICKS: Ticks = 74;
/// Estimation of how many ticks fit in a single second.
#[allow(
    clippy::cast_possible_wrap,
    reason = "the uint quotient initialises the int32_t constant"
)]
pub const TICKS_PER_SECOND: Ticks = (1000 / MILLISECONDS_PER_TICK) as Ticks;

/// Cycle duration for updating station rating.
pub const STATION_RATING_TICKS: Ticks = 185;
/// Cycle duration for updating station acceptance.
pub const STATION_ACCEPTANCE_TICKS: Ticks = 250;
/// Cycle duration for cleaning dead links.
pub const STATION_LINKGRAPH_TICKS: Ticks = 504;
/// Cycle duration for aging cargo.
pub const CARGO_AGING_TICKS: Ticks = 185;
/// Cycle duration for industry production.
pub const INDUSTRY_PRODUCE_TICKS: Ticks = 256;
/// Cycle duration for towns trying to grow (this originates from the size of the town array in
/// TTD).
pub const TOWN_GROWTH_TICKS: Ticks = 70;
/// Cycle duration for lumber mill's extra action.
pub const INDUSTRY_CUT_TREE_TICKS: Ticks = INDUSTRY_PRODUCE_TICKS * 2;
