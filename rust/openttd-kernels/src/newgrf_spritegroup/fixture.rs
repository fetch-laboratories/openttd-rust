/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Sprite groups for the tests of the features that resolve them: each leaked, as the pool's
//! groups outlive every test, and evaluated by the production resolver.
#![deny(unsafe_code)]
use super::{
    CallbackResult, CallbackResultSpriteGroup, DeterministicSpriteGroup,
    DeterministicSpriteGroupAdjust, DeterministicSpriteGroupAdjustOperation as Operation,
    DeterministicSpriteGroupResult, DeterministicSpriteGroupSize, RandomizedSpriteGroup,
    RandomizedSpriteGroupCompareMode, Services, SpriteGroup, SpriteGroupID, VarSpriteGroupScope,
};
use crate::industrytype::NativeVec;
use crate::test_kit::leak;
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The airport table of [`use_airports`].
    static AIRPORTS: Cell<*const crate::newgrf_airport::Services> = const { Cell::new(ptr::null()) };
}

/// The evaluator's table, for a shared table's `sprite_groups`.
pub(crate) extern "C" fn sprite_groups() -> *const Services {
    let mut global = crate::newgrf::TEST_TABLE;
    global.shared = &crate::test_tables::SHARED;
    leak(Services {
        airport: AIRPORTS.get(),
        global: leak(global),
        ..super::TEST_TABLE
    })
}

/// Evaluate airport groups of this thread over `airports`.
pub(crate) fn use_airports(airports: *const crate::newgrf_airport::Services) {
    AIRPORTS.set(airports);
}

/// A group that answers `result`.
pub(crate) fn callback_result(result: CallbackResult) -> *const SpriteGroup {
    &raw const leak(CallbackResultSpriteGroup {
        base: SpriteGroup::of::<CallbackResultSpriteGroup>(SpriteGroupID::Invalid),
        result,
    })
    .base
}

/// One adjust over 32 bits.
pub(crate) fn adjust(
    operation: Operation,
    variable: u8,
    parameter: u8,
    and_mask: u32,
) -> DeterministicSpriteGroupAdjust {
    DeterministicSpriteGroupAdjust {
        operation,
        variable,
        parameter,
        and_mask,
        ..DeterministicSpriteGroupAdjust::DEFAULT
    }
}

/// The adjusts that store the variable `variable` with `parameter` in temporary register
/// `register`.
pub(crate) fn store(
    variable: u8,
    parameter: u8,
    register: u32,
) -> [DeterministicSpriteGroupAdjust; 2] {
    [
        adjust(Operation::DSGA_OP_RST, variable, parameter, u32::MAX),
        adjust(Operation::DSGA_OP_STO, 0x1A, 0, register),
    ]
}

/// A 32 bit deterministic group of `scope` that evaluates `adjusts`, then answers `group`, or
/// the value it calculated without one.
pub(crate) fn deterministic(
    scope: VarSpriteGroupScope,
    adjusts: Vec<DeterministicSpriteGroupAdjust>,
    group: Option<*const SpriteGroup>,
) -> *const SpriteGroup {
    &raw const leak(DeterministicSpriteGroup {
        var_scope: scope,
        size: DeterministicSpriteGroupSize::DSG_SIZE_DWORD,
        adjusts: NativeVec::from_vec(adjusts),
        default_result: DeterministicSpriteGroupResult {
            calculated_result: group.is_none(),
            group: group.unwrap_or(ptr::null()),
        },
        ..DeterministicSpriteGroup::new(SpriteGroup::of::<DeterministicSpriteGroup>(
            SpriteGroupID::Invalid,
        ))
    })
    .base
}

/// A random group of two equal choices, `group`, over the random bit `lowest_randbit`, which
/// `triggers` reseed as `cmp_mode` says.
pub(crate) fn randomized(
    cmp_mode: RandomizedSpriteGroupCompareMode,
    triggers: u8,
    lowest_randbit: u8,
    group: *const SpriteGroup,
) -> *const SpriteGroup {
    &raw const leak(RandomizedSpriteGroup {
        cmp_mode,
        triggers,
        lowest_randbit,
        groups: NativeVec::from_vec(vec![group; 2]),
        ..RandomizedSpriteGroup::new(SpriteGroup::of::<RandomizedSpriteGroup>(
            SpriteGroupID::Invalid,
        ))
    })
    .base
}
