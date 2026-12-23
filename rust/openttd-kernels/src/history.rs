/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `misc/history.cpp` and `misc/history_func.hpp`: functions for storing historical data.
//!
//! Safety contract: a query reads an initialized `HistoryData` array and writes one result,
//! which may be an element of that array, under the original range's index preconditions.

use crate::bitmath_func::{gb_u64, has_bit64, sb_u64};
use crate::history_type::{HISTORY_MAX_DIVISION, HistoryData, HistoryRange, ValidHistoryMask};

crate::abi::layouts! {
    fn abi_layout;
    "HistoryRange" ["probe"] => crate::history_type::HistoryRange {
        hr, periods, records, first, last, division, total_division,
    };

}

/// `SumHistory<T>`: sum history data elements.
/// The summation should prevent overflowing, and perform transformations relevant to the type
/// of data.
pub(crate) trait HistoryElement: Copy + Default {
    /// `SumHistory<T>(history)`: the sum of `history`'s elements.
    fn sum_history(history: &[Self]) -> Self;
}

/// `UpdateValidHistory`: update mask of valid records for a historical data.
/// Call only for the largest history range sub-division. Takes the valid history records,
/// the history range to update mask for and the current economy month; returns the updated
/// records.
pub(crate) fn update_valid_history(
    mut valid_history: ValidHistoryMask,
    hr: &HistoryRange,
    cur_month: u32,
) -> ValidHistoryMask {
    /* Update for subdivisions first. */
    if let Some(sub) = hr.hr {
        valid_history = update_valid_history(valid_history, sub, cur_month);
    }

    /* No need to update if our last entry is marked valid. */
    // `hr.last - 1` is an `int`, which `HasBit`'s `uint8_t` parameter narrows.
    if has_bit64(valid_history, hr.last.wrapping_sub(1)) {
        return valid_history;
    }
    /* Is it the right time for this history range? */
    if !cur_month.is_multiple_of(u32::from(hr.total_division)) {
        return valid_history;
    }
    /* Is the previous history range valid yet? */
    // `hr.first - hr.division` is an `int`, which `HasBit`'s `uint8_t` parameter narrows.
    if hr.division != 1 && !has_bit64(valid_history, hr.first.wrapping_sub(hr.division)) {
        return valid_history;
    }

    // `GB` returns `uint`, so the shift is at 32 bits and drops bit 31; only `| 1ULL` widens.
    let records = gb_u64(valid_history, hr.first, hr.records).wrapping_shl(1);
    sb_u64(
        &mut valid_history,
        hr.first,
        hr.records,
        u64::from(records) | 1,
    );
    valid_history
}

/// `IsValidHistory`: test if history data is valid, without extracting data. Takes the mask
/// of valid history records, the history range to test and the age of data to test; returns
/// true iff the data for history range and age is valid.
#[allow(
    clippy::cast_possible_truncation,
    reason = "HasBit's uint8_t parameter narrows the uint slot (core/bitmath_func.hpp)"
)]
pub(crate) fn is_valid_history(
    valid_history: ValidHistoryMask,
    hr: &HistoryRange,
    age: u32,
) -> bool {
    match hr.hr {
        None => {
            if age < u32::from(hr.periods) {
                let slot = u32::from(hr.first).wrapping_add(age);
                return has_bit64(valid_history, slot as u8);
            }
        }
        Some(sub) => {
            if age.wrapping_mul(u32::from(hr.division))
                < (i32::from(sub.periods) - i32::from(hr.division)).cast_unsigned()
            {
                let start = age.wrapping_mul(u32::from(hr.division)).wrapping_add(
                    (u32::from(crate::timer_game_common::economy_month())
                        / u32::from(sub.division))
                        % u32::from(hr.division),
                );
                return is_valid_history(valid_history, sub, start);
            }
            if age < u32::from(hr.periods) {
                let slot = u32::from(hr.first).wrapping_add(age).wrapping_sub(
                    (u32::from(sub.periods) / u32::from(hr.division)).wrapping_sub(1),
                );
                return has_bit64(valid_history, slot as u8);
            }
        }
    }
    false
}

/// `RotateHistory`: rotate historical data.
/// Call only for the largest history range sub-division. Takes the historical data to rotate,
/// the mask of valid history records, the history range to rotate and the current economy
/// month.
pub(crate) fn rotate_history<T: HistoryElement>(
    history: &mut HistoryData<T>,
    valid_history: ValidHistoryMask,
    hr: &HistoryRange,
    cur_month: u32,
) {
    if let Some(sub) = hr.hr {
        rotate_history(history, valid_history, sub, cur_month);
    }
    if !cur_month.is_multiple_of(u32::from(hr.total_division)) {
        return;
    }

    let (first, last) = (usize::from(hr.first), usize::from(hr.last));
    history.copy_within(first..last - 1, first + 1);

    if hr.total_division == 1 {
        history[first] = history[first - 1];
        history[0] = T::default();
    } else if has_bit64(valid_history, hr.first.wrapping_sub(hr.division)) {
        // `HasBit`'s `uint8_t` parameter narrows the `int` index, as `wrapping_sub` does.
        let sum_first = first - usize::from(hr.division);
        let sum_last = sum_first + usize::from(hr.division);
        history[first] = T::sum_history(&history[sum_first..sum_last]);
    }
}

/// `GetAndResetAccumulatedAverage<uint16_t>`: get an average value for the previous month, as
/// reset for the next month. `total` is the accrued total to average, and is reset to zero.
pub(crate) fn get_and_reset_accumulated_average(total: &mut u32) -> u16 {
    let result = crate::math::clamp_to_u16(i64::from(
        *total / 1.max(crate::timer_game_common::days_since_last_month()),
    ));
    *total = 0;
    result
}

/// `GetHistory`: get historical data. Takes the history data to extract from, the mask of
/// valid history records, the history range and the age of data to get; writes the extracted
/// historical data to `result` and returns whether the data for this history range and age
/// is valid, or `None` where the original reaches `NOT_REACHED()`.
///
/// `history` and `result` are raw pointers because `result` may be an element of `history`.
///
/// # Safety
/// The module's contract: `history` is an initialized `HistoryData<T>` and `result` is
/// writable.
#[allow(
    unsafe_code,
    reason = "reads the history array and writes a result that may alias it"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "HasBit's uint8_t parameter narrows the uint slot (core/bitmath_func.hpp)"
)]
pub(crate) unsafe fn get_history<T: HistoryElement>(
    history: *const T,
    valid_history: ValidHistoryMask,
    hr: &HistoryRange,
    age: u32,
    result: *mut T,
) -> Option<bool> {
    match hr.hr {
        None => {
            if age < u32::from(hr.periods) {
                let slot = u32::from(hr.first).wrapping_add(age);
                // SAFETY: This function's contract; the read ends before the aliasing write.
                unsafe { result.write(history.add(slot as usize).read()) };
                return Some(has_bit64(valid_history, slot as u8));
            }
        }
        Some(sub) => {
            if age.wrapping_mul(u32::from(hr.division))
                < (i32::from(sub.periods) - i32::from(hr.division)).cast_unsigned()
            {
                let mut is_valid = false;
                // Default-initialized only because Rust requires it: the loop overwrites every
                // entry the reducer consumes before it runs, as the original's uncleared array
                // relies on.
                let mut tmp_result = [T::default(); HISTORY_MAX_DIVISION as usize];
                let start = age.wrapping_mul(u32::from(hr.division)).wrapping_add(
                    (u32::from(crate::timer_game_common::economy_month())
                        / u32::from(sub.division))
                        % u32::from(hr.division),
                );
                let mut i = start;
                while i != start.wrapping_add(u32::from(hr.division)) {
                    let element = &raw mut tmp_result[i.wrapping_sub(start) as usize];
                    // SAFETY: This function's contract; each scratch element is distinct.
                    is_valid |= unsafe { get_history(history, valid_history, sub, i, element) }?;
                    i = i.wrapping_add(1);
                }
                let sum = T::sum_history(&tmp_result[..usize::from(hr.division)]);
                // SAFETY: This function's contract.
                unsafe { result.write(sum) };
                return Some(is_valid);
            }
            if age < u32::from(hr.periods) {
                let slot = u32::from(hr.first).wrapping_add(age).wrapping_sub(
                    (u32::from(sub.periods) / u32::from(hr.division)).wrapping_sub(1),
                );
                // SAFETY: This function's contract; the read ends before the aliasing write.
                unsafe { result.write(history.add(slot as usize).read()) };
                return Some(has_bit64(valid_history, slot as u8));
            }
        }
    }
    None
}

/// `IsValidHistory` for C++.
///
/// # Safety
/// `hr` is a live range.
#[allow(unsafe_code, reason = "reads the range C++ passes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_history_is_valid(
    mask: u64,
    hr: *const HistoryRange,
    age: u32,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(is_valid_history(mask, unsafe { &*hr }, age))
}

/// `GetHistory<Industry::ProducedHistory>` for C++; an age past the range takes the native
/// `NOT_REACHED()`.
///
/// # Safety
/// `history` is an initialized `HistoryData`, `result` writable (possibly an element of
/// `history`) and `hr` a live range.
#[expect(unsafe_code, reason = "reads the history and range C++ passes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_history_get_produced(
    history: *const crate::industry::ProducedHistory,
    mask: u64,
    hr: *const HistoryRange,
    age: u32,
    result: *mut crate::industry::ProducedHistory,
) -> u8 {
    // SAFETY: This function's contract.
    match unsafe { get_history(history, mask, &*hr, age, result) } {
        Some(is_valid) => u8::from(is_valid),
        None => crate::services_assert::not_reached(),
    }
}

/// `GetHistory<Industry::AcceptedHistory>` for C++; an age past the range takes the native
/// `NOT_REACHED()`.
///
/// # Safety
/// As [`openttd_rust_history_get_produced`].
#[expect(unsafe_code, reason = "reads the history and range C++ passes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_history_get_accepted(
    history: *const crate::industry::AcceptedHistory,
    mask: u64,
    hr: *const HistoryRange,
    age: u32,
    result: *mut crate::industry::AcceptedHistory,
) -> u8 {
    // SAFETY: This function's contract.
    match unsafe { get_history(history, mask, &*hr, age, result) } {
        Some(is_valid) => u8::from(is_valid),
        None => crate::services_assert::not_reached(),
    }
}

/// `GetHistory<Town::SuppliedHistory>` for C++; an age past the range takes the native
/// `NOT_REACHED()`.
///
/// # Safety
/// As [`openttd_rust_history_get_produced`].
#[allow(unsafe_code, reason = "reads the history and range C++ passes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_history_get_town(
    history: *const crate::town::SuppliedHistory,
    mask: u64,
    hr: *const HistoryRange,
    age: u32,
    result: *mut crate::town::SuppliedHistory,
) -> u8 {
    // SAFETY: This function's contract.
    match unsafe { get_history(history, mask, &*hr, age, result) } {
        Some(is_valid) => u8::from(is_valid),
        None => crate::services_assert::not_reached(),
    }
}

#[cfg(test)]
mod comparison_tests {
    //! Original-only `history-comparison.cpp` observations (#736 U); see the oracle header.
    //! `UpdateValidHistory`, `RotateHistory`, `IsValidHistory` and the industry/town
    //! `GetHistory` queries call the production Rust bodies; the uint16 queries reuse the same
    //! generic `get_history` with the probe's reducer.
    use super::{
        HistoryElement, HistoryRange, is_valid_history, rotate_history, update_valid_history,
    };
    use crate::industry::{AcceptedHistory, ProducedHistory};
    use crate::oracle;
    use crate::town::SuppliedHistory;

    const ORACLE: &str = include_str!("history/comparison-oracle.txt");
    const RECORDS: usize = crate::history_type::HISTORY_RECORDS;
    type Sections<'a> = std::collections::HashMap<&'a str, oracle::Section<'a>>;

    /// The probe's `SumHistory<uint16_t>`: `ClampTo<uint16_t>` of the plain total.
    impl HistoryElement for u16 {
        fn sum_history(history: &[Self]) -> Self {
            let total: u32 = history.iter().map(|&v| u32::from(v)).sum();
            u16::try_from(total).unwrap_or(u16::MAX)
        }
    }

    /// The production `HistoryRange` constructors, chained to their parent range.
    /// Each range lives for the rest of the test process, as the original's static ranges do.
    fn initial(periods: u8) -> &'static HistoryRange {
        Box::leak(Box::new(HistoryRange::new(periods)))
    }

    fn sub(hr: &'static HistoryRange, division: u8, periods: u8) -> &'static HistoryRange {
        Box::leak(Box::new(HistoryRange::subdividing(hr, division, periods)))
    }

    /// The production `GetHistory` over an array and a distinct result.
    #[allow(unsafe_code, reason = "queries a live array into a distinct result")]
    fn get<T: HistoryElement>(
        history: &[T; RECORDS],
        mask: u64,
        hr: &HistoryRange,
        age: u32,
        result: &mut T,
    ) -> Option<bool> {
        // SAFETY: An initialized array and a distinct writable result.
        unsafe { super::get_history(history.as_ptr(), mask, hr, age, result) }
    }

    fn set_month(month: u32) {
        crate::timer_game_common::set_economy_month(u8::try_from(month).unwrap());
    }

    /// One test: every part sets the process-wide economy month its queries read, under the
    /// lock the other tests that set the clocks take.
    #[test]
    fn history_queries_match_original() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let o = oracle::parse(ORACLE);
        let month_range = initial(24);
        let quarter = sub(month_range, 3, 24);
        let year = sub(quarter, 4, 24);
        scalars(&o);
        production(&o, year);
        fillers(&o, quarter);
    }

    /// The probe's seven ages: `IsValidHistory`, then `GetHistory` or its fatal.
    fn query_ages(
        history: &[u16; RECORDS],
        mask: u64,
        hr: &HistoryRange,
        inputs: &str,
    ) -> Vec<(String, String)> {
        let periods = u32::from(hr.periods);
        let ages = [
            0,
            periods / 2,
            periods - 1,
            periods,
            periods + 1,
            u32::MAX,
            0x4000_0000,
        ];
        ages.into_iter()
            .map(|age| {
                let first = u8::from(is_valid_history(mask, hr, age));
                let mut result = 999_u16;
                let output = match get(history, mask, hr, age, &mut result) {
                    Some(valid) => format!("{first} {} {result}", u8::from(valid)),
                    None => format!("{first} fatal {result}"),
                };
                (format!("{inputs} age {age}"), output)
            })
            .collect()
    }

    fn scalars(o: &Sections<'_>) {
        let month_range = initial(24);
        let quarter = sub(month_range, 3, 24);
        let year = sub(quarter, 4, 24);
        let wide = initial(40);
        let small = initial(2);
        let middle = sub(small, 2, 4);
        let upper = sub(middle, 2, 5);
        let fourth = sub(upper, 1, 5);
        let one = initial(4);
        let two = sub(one, 1, 4);
        let three = sub(two, 1, 4);
        let four = sub(three, 1, 4);
        let five = sub(four, 1, 4);
        let ranges: [&HistoryRange; 9] = [
            month_range,
            quarter,
            year,
            wide,
            small,
            middle,
            fourth,
            five,
            upper,
        ];
        let masks = [
            0,
            1,
            2,
            4,
            8,
            0x00AA_AAAA,
            1 << 24,
            1 << 41,
            (1 << 35) | (1 << 63),
            u64::MAX,
        ];

        let mut history = [0_u16; RECORDS];
        for (i, value) in history.iter_mut().enumerate() {
            *value = u16::try_from(i * 13 + 7).unwrap();
        }
        let (mut updates, mut queries) = (Vec::new(), Vec::new());
        // Probe order: range, then month, then mask.
        for case in 0..ranges.len() * 12 * masks.len() {
            let (index, mask_index) = (case / (12 * masks.len()), case % masks.len());
            let month = u32::try_from(case / masks.len() % 12).unwrap();
            let (hr, mask) = (ranges[index], masks[mask_index]);
            set_month((month + 5) % 12);
            let inputs = format!("range {index} month {month} mask {mask_index}");
            updates.push((
                inputs.clone(),
                update_valid_history(mask, hr, month).to_string(),
            ));
            queries.extend(query_ages(&history, mask, hr, &inputs));
        }
        oracle::check(o, "update", updates);
        oracle::check(o, "query", queries);

        // Multiplication wraps before the age guard, yielding a defined in-range query.
        let mut plain = [0_u16; RECORDS];
        for (i, value) in plain.iter_mut().enumerate() {
            *value = u16::try_from(i).unwrap();
        }
        let wrapped = (0..12).map(|month| {
            set_month(month);
            let mut result = 999_u16;
            let valid = get(&plain, u64::MAX, quarter, 0x5555_5556, &mut result);
            let output = valid.map_or_else(
                || "fatal".to_owned(),
                |v| format!("{} {result}", u8::from(v)),
            );
            (format!("month {month}"), output)
        });
        oracle::check(o, "wrapped-quarter", wrapped.collect::<Vec<_>>());
    }

    fn production(o: &Sections<'_>, year: &HistoryRange) {
        let mut produced = [ProducedHistory::default(); RECORDS];
        let mut accepted = [AcceptedHistory::default(); RECORDS];
        let mut supplied = [SuppliedHistory::default(); RECORDS];
        for i in 0..RECORDS {
            let n = u32::try_from(i).unwrap();
            produced[i] = ProducedHistory {
                production: u16::try_from(n * 37).unwrap(),
                transported: u16::try_from(n * 13).unwrap(),
            };
            accepted[i] = AcceptedHistory {
                accepted: u16::try_from(n * 11).unwrap(),
                waiting: u16::try_from(n * 17).unwrap(),
            };
            supplied[i] = SuppliedHistory {
                production: u32::MAX - n * 97,
                transported: 0x8000_0000 + n * 13,
            };
        }
        let (mut production, mut rotated) = (Vec::new(), Vec::new());
        for month in 0..12 {
            set_month(month);
            for age in [0, 1, 4, 5, 23] {
                let (mut p, mut a, mut t) = (
                    ProducedHistory::default(),
                    AcceptedHistory::default(),
                    SuppliedHistory::default(),
                );
                let vp = u8::from(get(&produced, 4, year, age, &mut p).expect("in range"));
                let va = u8::from(get(&accepted, 4, year, age, &mut a).expect("in range"));
                let vt = u8::from(get(&supplied, 4, year, age, &mut t).expect("in range"));
                production.push((
                    format!("month {month} age {age}"),
                    format!(
                        "{vp} {} {} {va} {} {} {vt} {} {}",
                        p.production,
                        p.transported,
                        a.accepted,
                        a.waiting,
                        t.production,
                        t.transported
                    ),
                ));
            }
            let (mut p, mut a, mut t) = (produced, accepted, supplied);
            rotate_history(&mut p, u64::MAX, year, month);
            rotate_history(&mut a, u64::MAX, year, month);
            rotate_history(&mut t, u64::MAX, year, month);
            let fields: Vec<String> = [0, 1, 24, 25, 41, 42, 60]
                .iter()
                .map(|&i| {
                    let (p, a, t) = (p[i], a[i], t[i]);
                    format!(
                        "{} {} {} {} {} {}",
                        p.production,
                        p.transported,
                        a.accepted,
                        a.waiting,
                        t.production,
                        t.transported
                    )
                })
                .collect();
            rotated.push((format!("month {month}"), fields.join(" ")));
        }
        oracle::check(o, "production", production);
        oracle::check(o, "production-rotate", rotated);

        // Nested quarter rounding versus one flattened yearly reduction.
        let mut grouped = [ProducedHistory::default(); RECORDS];
        for (i, value) in [0, 0, 2, 0, 0, 2, 0, 0, 2, 2, 2, 2].into_iter().enumerate() {
            grouped[i + 1].production = value;
        }
        set_month(0);
        let mut nested = ProducedHistory::default();
        get(&grouped, u64::MAX, year, 0, &mut nested).expect("in range");
        let flattened = <ProducedHistory as HistoryElement>::sum_history(&grouped[1..13]);
        let grouping = format!("{} {}", nested.production, flattened.production);
        oracle::check(o, "grouping", [("nested year 0".to_owned(), grouping)]);
    }

    /// One `FillFromHistory<6>` call: both fillers see each age's event in turn.
    fn fill_events(
        filled: &[u16; RECORDS],
        mask: u64,
        quarter: &HistoryRange,
        present: bool,
    ) -> String {
        let mut result = 0_u16;
        let mut events = Vec::new();
        for i in 0..6_u32 {
            let age = 5 - i;
            let event = match (
                present,
                present && get(filled, mask, quarter, age, &mut result).expect("in range"),
            ) {
                (true, true) => format!("F:{result}"),
                (false, _) if is_valid_history(mask, quarter, age) => "Z".to_owned(),
                _ => "I".to_owned(),
            };
            events.push(format!("1:{i}:{event}"));
            events.push(format!("2:{i}:{event}"));
        }
        events.join(" ")
    }

    /// `FillFromHistory<6>` over `HISTORY_QUARTER` with two fillers, present or absent.
    fn fillers(o: &Sections<'_>, quarter: &HistoryRange) {
        let mut filled = [0_u16; RECORDS];
        for (i, value) in filled.iter_mut().enumerate() {
            *value = u16::try_from(i * 7).unwrap();
        }
        let mut fillers = Vec::new();
        // Probe order: month, then mask, then absent before present.
        for case in 0..72_u32 {
            let (month, present) = (case / 6, case % 2 == 1);
            let mask = [0, 4, u64::MAX][usize::try_from(case / 2 % 3).unwrap()];
            set_month(month);
            let inputs = format!("month {month} mask {mask} present {present}");
            fillers.push((inputs, fill_events(&filled, mask, quarter, present)));
        }
        oracle::check(o, "fillers", fillers);
    }

    /// `src/tests/history_func.cpp`'s "History Rotation and Reporting tests" over the production
    /// bodies: 24 years of a decreasing series, each month updated and rotated as the monthly
    /// loops do, then every month, quarter and year at each age against the original test's
    /// closed forms, and each quarter and year against the sum of its parts. The oracle test
    /// rotates once from a fixed state; it holds no history built by repeated rotation.
    #[test]
    fn rotation_and_reporting_match_the_original_test() {
        use crate::history_type::{
            HISTORY_MONTH, HISTORY_PERIODS, HISTORY_QUARTER, HISTORY_YEAR, THIS_MONTH,
        };
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved = crate::timer_game_common::economy_month();
        // The original test reads `TimerGameEconomy::month` at its initial value.
        set_month(0);
        let mut history = [0_u16; RECORDS];
        let mut valid_history = 0;

        /* Fill the history with decreasing data points for 24 years of history. This ensures
         * that no data period should contain the same value as another period. */
        let periods = u32::from(HISTORY_PERIODS);
        let mut i = u16::try_from(12 * periods).unwrap();
        for date in 1..=12 * periods {
            history[usize::from(THIS_MONTH)] = i;
            valid_history = update_valid_history(valid_history, &HISTORY_YEAR, date % 12);
            rotate_history(&mut history, valid_history, &HISTORY_YEAR, date % 12);
            i -= 1;
        }
        // The original's `GetHistory` helper: the value, with an empty mask.
        let value = |hr: &HistoryRange, age: u32| {
            let mut result = 0_u16;
            get(&history, 0, hr, age, &mut result).expect("in range");
            u32::from(result)
        };

        /* With the decreasing sequence, the expected value is triangle number (x*x+n)/2 and
         * the square of the total divisions. */
        let expected = |x: u32, j: u32| x * (x + 1) / 2 + x * x * j;
        for j in 0..periods {
            assert_eq!(value(&HISTORY_MONTH, j), expected(1, j), "month {j}");
            assert_eq!(value(&HISTORY_QUARTER, j), expected(3, j), "quarter {j}");
            assert_eq!(value(&HISTORY_YEAR, j), expected(12, j), "year {j}");
        }

        /* Double-check quarter history matches summed month history. */
        for quarter in 0..8 {
            let months: u32 = (0..3).map(|m| value(&HISTORY_MONTH, quarter * 3 + m)).sum();
            assert_eq!(
                months,
                value(&HISTORY_QUARTER, quarter),
                "quarter {quarter}"
            );
        }

        /* Double-check year history matches summed quarter history. */
        for year in 0..6 {
            let quarters: u32 = (0..4).map(|q| value(&HISTORY_QUARTER, year * 4 + q)).sum();
            assert_eq!(quarters, value(&HISTORY_YEAR, year), "year {year}");
        }
        crate::timer_game_common::set_economy_month(saved);
    }

    /// `UpdateValidHistory`'s `GB(...) << 1ULL` shifts the `uint` that `GB` returns: on a
    /// 40-record range whose window has bit 31 set, the shift drops that bit, and only
    /// `| 1ULL` widens. No oracle case sets that bit.
    #[test]
    fn update_shifts_the_window_at_32_bits() {
        let hr = HistoryRange::new(40);
        // Window bit 31 is mask bit 32; the last record, mask bit 40, is clear.
        let mask = 1_u64 << 32;
        let window = (1_u64 << hr.records) - 1;
        let gb = u32::try_from((mask >> hr.first) & window & u64::from(u32::MAX)).unwrap();
        let expected = (mask & !(window << hr.first)) | ((u64::from(gb << 1) | 1) << hr.first);
        assert_eq!(expected, 2);
        assert_eq!(update_valid_history(mask, &hr, 0), expected);
    }

    /// What the ending child writes before it exits with `ENDED`.
    const ENDED_MARKER: &str = "openttd-rust test: history NOT_REACHED reached";
    const ENDED: i32 = 85;

    /// `GetHistory` past a range's periods reaches `NOT_REACHED()`: the industry export takes
    /// the native unreachable path, where the oracle records a fatal outcome.
    #[test]
    #[allow(
        unsafe_code,
        reason = "binds the native policy and calls the export as C++ does"
    )]
    fn industry_query_past_the_range_is_not_reached() {
        extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
            eprintln!("{ENDED_MARKER}");
            std::process::exit(ENDED);
        }
        extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("no assertion fails before NOT_REACHED");
        }
        if crate::services_assert::isolate_test_ends(
            "history::comparison_tests::industry_query_past_the_range_is_not_reached",
            ENDED,
            ENDED_MARKER,
        ) {
            return;
        }
        let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            not_reached,
            ..crate::test_tables::SHARED
        }));
        // SAFETY: The leaked shared table and this thread's map statics live through the child.
        unsafe { crate::services_assert::bind_test_policy(check, shared) };
        let history = [ProducedHistory::default(); RECORDS];
        let mut result = ProducedHistory::default();
        // SAFETY: An initialized array, a distinct result and a static range.
        unsafe {
            super::openttd_rust_history_get_produced(
                history.as_ptr(),
                u64::MAX,
                &raw const crate::history_type::HISTORY_MONTH,
                u32::from(crate::history_type::HISTORY_PERIODS),
                &raw mut result,
            );
        }
        unreachable!("NOT_REACHED ends the child");
    }
}
