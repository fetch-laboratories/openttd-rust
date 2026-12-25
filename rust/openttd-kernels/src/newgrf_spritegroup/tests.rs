/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `DeterministicSpriteGroup::Resolve` over one unpooled group record.
use super::{
    DeterministicSpriteGroup, DeterministicSpriteGroupAdjust,
    DeterministicSpriteGroupAdjustOperation, DeterministicSpriteGroupAdjustType,
    DeterministicSpriteGroupResult, DeterministicSpriteGroupSize, ResolverObject, ResolverResult,
    Services, SpriteGroup, SpriteGroupID,
};
use crate::industrytype::NativeVec;
use crate::newgrf_callbacks::CallbackID;
use std::ptr;

/// A deterministic group of the base class's scope, resolved with no profiler.
type Group = DeterministicSpriteGroup;

/// The table of a group whose scope is the base class's: no profiler.
const TABLE: Services = super::TEST_TABLE;

/// A group of `size` whose one adjust adds `callback_param1` (variable 0x10), halved by a
/// division, to the last value, and whose default result is the calculated value.
fn halving_group(size: DeterministicSpriteGroupSize) -> Group {
    Group {
        size,
        adjusts: NativeVec::from_vec(vec![DeterministicSpriteGroupAdjust {
            operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_ADD,
            r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_DIV,
            variable: 0x10,
            parameter: 0,
            shift_num: 0,
            and_mask: 0xFFFF_FFFF,
            add_val: 0,
            divmod_val: 2,
            subroutine: ptr::null(),
        }]),
        default_result: DeterministicSpriteGroupResult {
            calculated_result: true,
            group: ptr::null(),
        },
        ..DeterministicSpriteGroup::new(SpriteGroup::of::<DeterministicSpriteGroup>(
            SpriteGroupID::Invalid,
        ))
    }
}

/// Resolve `group` as the root of a record with no file whose `callback_param1` is `param1`.
#[allow(unsafe_code, reason = "resolves a live stack record")]
fn resolve(group: &Group, param1: u32) -> (ResolverResult, u32) {
    let mut ro = ResolverObject::new(ptr::null(), CallbackID::from_underlying(0x123), param1, 0);
    ro.root_spritegroup = &raw const group.base;
    // SAFETY: The record, its base scopes and its group are live for the call.
    let result = unsafe { ResolverObject::do_resolve(&TABLE, &raw mut ro) };
    (result, ro.last_value)
}

/// A word group evaluates `EvalAdjustT<uint16_t, int16_t>`: `0x18005` narrows to the `int16_t`
/// `-32763`, which divides to `-16381`, `0xFFFFC003` as `uint32_t`; the addition to the last
/// value `0` is truncated to `0xC003`, the group's last value, and the calculated result is
/// its low 15 bits, `0x4003`.
#[test]
fn word_group_narrows_its_operands_and_result() {
    let group = halving_group(DeterministicSpriteGroupSize::DSG_SIZE_WORD);
    assert_eq!(
        resolve(&group, 0x0001_8005),
        (ResolverResult::CallbackResult(0x4003), 0xC003)
    );
}

/// `DeterministicSpriteGroup::Resolve`'s `default: NOT_REACHED()` over a size outside the
/// three: a size of 3 ends at the native unreachable path.
#[test]
fn invalid_size_is_not_reached() {
    crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
    let group = halving_group(DeterministicSpriteGroupSize::from_underlying(3));
    let _ = resolve(&group, 0x0001_8005);
}

/// What the table's division slots return in place of the native trap.
const QUOTIENT: i32 = 0x5EED;
const REMAINDER: i32 = 0x5EE0;

#[cfg(test)]
thread_local! {
    /// The native divisions the evaluator asked for: the slot, the dividend and the divisor.
    static DIVISIONS: std::cell::RefCell<Vec<(&'static str, i32, i32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
extern "C" fn record_divide(a: i32, b: i32) -> i32 {
    DIVISIONS.with_borrow_mut(|calls| calls.push(("divide", a, b)));
    QUOTIENT
}
extern "C" fn record_remainder(a: i32, b: i32) -> i32 {
    DIVISIONS.with_borrow_mut(|calls| calls.push(("remainder", a, b)));
    REMAINDER
}

/// The base table with the recording division slots.
const DIVISION_TABLE: Services = Services {
    divide: record_divide,
    remainder: record_remainder,
    ..super::TEST_TABLE
};

/// One adjust of `operation` and `type` over all bits, with `divmod_val`.
fn adjust(
    operation: DeterministicSpriteGroupAdjustOperation,
    r#type: DeterministicSpriteGroupAdjustType,
    divmod_val: u32,
) -> DeterministicSpriteGroupAdjust {
    DeterministicSpriteGroupAdjust {
        operation,
        r#type,
        variable: 0x10,
        parameter: 0,
        shift_num: 0,
        and_mask: 0xFFFF_FFFF,
        add_val: 0,
        divmod_val,
        subroutine: ptr::null(),
    }
}

/// `EvalAdjustT<U, S>` of `adjust` on `last_value` and `value`, with the native divisions it
/// asked for.
#[allow(unsafe_code, reason = "evaluates a live stack adjust")]
fn eval<T: super::AdjustSize>(
    adjust: &DeterministicSpriteGroupAdjust,
    last_value: u32,
    value: u32,
) -> (u32, Vec<(&'static str, i32, i32)>) {
    DIVISIONS.with_borrow_mut(Vec::clear);
    // SAFETY: The adjust is live, and a division operation reaches neither the object nor the
    // scope.
    let result = unsafe {
        super::eval_adjust_t::<T>(
            adjust,
            &DIVISION_TABLE,
            ptr::null_mut(),
            super::ScopeResolver::base(ptr::null_mut()),
            last_value,
            value,
        )
    };
    (result, DIVISIONS.with_borrow_mut(std::mem::take))
}

/// A byte or word divisor operation tests the whole `value` and divides by its narrowed form:
/// a non-zero `value` whose low byte or word is zero divides by zero, which the native division
/// performs, and the evaluator carries on with what it returns. A zero `value` returns the last
/// value and divides nothing.
#[test]
fn a_narrowed_zero_divisor_divides_natively() {
    use DeterministicSpriteGroupAdjustOperation as Op;
    use DeterministicSpriteGroupAdjustType as Type;
    for (op, slot, returned) in [
        (Op::DSGA_OP_SDIV, "divide", QUOTIENT),
        (Op::DSGA_OP_SMOD, "remainder", REMAINDER),
        (Op::DSGA_OP_UDIV, "divide", QUOTIENT),
        (Op::DSGA_OP_UMOD, "remainder", REMAINDER),
    ] {
        let a = adjust(op, Type::DSGA_TYPE_NONE, 0);
        // The original's int result returned as `U`.
        let [low, high, ..] = returned.to_le_bytes();
        let byte = u32::from(low);
        assert_eq!(eval::<(u8, i8)>(&a, 7, 0x100), (byte, vec![(slot, 7, 0)]));
        assert_eq!(eval::<(u8, i8)>(&a, 7, 0), (7, vec![]));
        let word = u32::from(u16::from_le_bytes([low, high]));
        assert_eq!(
            eval::<(u16, i16)>(&a, 7, 0x1_0000),
            (word, vec![(slot, 7, 0)])
        );
        assert_eq!(eval::<(u16, i16)>(&a, 7, 0), (7, vec![]));
    }
}

/// A dword division of `INT32_MIN` by `-1` overflows; the native division performs it, for the
/// adjust's own division and the signed operations. By `1` it divides in Rust.
#[test]
fn int32_min_by_minus_one_divides_natively() {
    use DeterministicSpriteGroupAdjustOperation as Op;
    use DeterministicSpriteGroupAdjustType as Type;
    const MIN: u32 = i32::MIN.cast_unsigned();
    const MINUS_ONE: u32 = u32::MAX;
    for (r#type, slot, returned) in [
        (Type::DSGA_TYPE_DIV, "divide", QUOTIENT),
        (Type::DSGA_TYPE_MOD, "remainder", REMAINDER),
    ] {
        let rst = adjust(Op::DSGA_OP_RST, r#type, MINUS_ONE);
        assert_eq!(
            eval::<(u32, i32)>(&rst, 0, MIN),
            (returned.cast_unsigned(), vec![(slot, i32::MIN, -1)])
        );
        let rst = adjust(Op::DSGA_OP_RST, r#type, 1);
        let in_rust = if r#type == Type::DSGA_TYPE_DIV {
            MIN
        } else {
            0
        };
        assert_eq!(eval::<(u32, i32)>(&rst, 0, MIN), (in_rust, vec![]));
    }
    for (op, slot, returned) in [
        (Op::DSGA_OP_SDIV, "divide", QUOTIENT),
        (Op::DSGA_OP_SMOD, "remainder", REMAINDER),
    ] {
        let a = adjust(op, Type::DSGA_TYPE_NONE, 0);
        assert_eq!(
            eval::<(u32, i32)>(&a, MIN, MINUS_ONE),
            (returned.cast_unsigned(), vec![(slot, i32::MIN, -1)])
        );
        let in_rust = if op == Op::DSGA_OP_SDIV { MIN } else { 0 };
        assert_eq!(eval::<(u32, i32)>(&a, MIN, 1), (in_rust, vec![]));
    }
}

/// `RandomizedSpriteGroup::Resolve` shifts by `lowest_randbit`, an unchecked byte of the file,
/// where the pinned x86-64 build wraps the count: by 64 in the 64-bit reseed and by 32 in the
/// 32-bit mask and index. A bit of 32 reseeds nothing and chooses as bit 0 does; 64 is bit 0 in
/// both.
#[test]
#[expect(unsafe_code, reason = "resolves a live stack record")]
fn a_random_bit_past_the_operand_wraps() {
    use super::test_groups::{callback, randomized};
    extern "C" fn random_bits(_: *const super::NativeScopeResolver) -> u32 {
        0b0110
    }
    let table = Services {
        random_bits,
        ..TABLE
    };
    let outcomes = [10, 11, 12, 13].map(callback);
    for (lowest_randbit, outcome, reseed) in [
        (0, 12, 0b0011),
        (1, 13, 0b0110),
        (32, 12, 0),
        (64, 12, 0b0011),
    ] {
        let mut ro = ResolverObject::new(ptr::null(), CallbackID::CBID_RANDOM_TRIGGER, 0, 0);
        ro.root_spritegroup = randomized(1, lowest_randbit, &outcomes);
        ro.waiting_random_triggers = 1;
        ro.scopes.default_scope.scope_class = super::ScopeClass::UNPORTED;
        // SAFETY: The record, its scopes and its leaked groups are live for the call.
        let result = unsafe { ResolverObject::do_resolve(&table, &raw mut ro) };
        assert_eq!(
            (result, ro.reseed),
            (ResolverResult::CallbackResult(outcome), [reseed, 0, 0]),
            "bit {lowest_randbit}"
        );
    }
}

/// The profiler's feature and item come from the C++ object of an unported class alone: every
/// converted class answers in Rust, and the base class has neither.
#[test]
#[expect(unsafe_code, reason = "asks a live stack record")]
fn only_an_unported_class_asks_its_cpp_object_for_the_profiler() {
    extern "C" fn feature(_: *const super::NativeResolverObject) -> u8 {
        5
    }
    extern "C" fn debug_id(_: *const super::NativeResolverObject) -> u32 {
        0x1399
    }
    let asking = Services {
        debug_id,
        feature,
        ..super::TEST_TABLE
    };
    let ask = |s: &Services, class| {
        let mut ro = ResolverObject::new(ptr::null(), CallbackID::from_underlying(0), 0, 0);
        ro.scopes.resolver_class = class;
        // SAFETY: The record is live, and neither class asked here reaches a scope's state.
        let answers = unsafe {
            (
                ResolverObject::get_feature(s, &raw const ro),
                ResolverObject::get_debug_id(s, &raw const ro),
            )
        };
        (answers.0.to_underlying(), answers.1)
    };
    assert_eq!(ask(&asking, super::ResolverClass::UNPORTED), (5, 0x1399));
    // These slots of the test table are unreachable.
    for class in [super::ResolverClass::BASE, super::ResolverClass::ROAD_STOP] {
        assert_eq!(ask(&super::TEST_TABLE, class), (0xFF, 0));
    }
}
