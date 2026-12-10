/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `DeterministicSpriteGroup::Resolve` over one stand-in group whose members the table's leaves
//! read.
use super::{
    DeterministicSpriteGroupAdjust, DeterministicSpriteGroupAdjustOperation,
    DeterministicSpriteGroupAdjustType, DeterministicSpriteGroupRange,
    DeterministicSpriteGroupResult, DeterministicSpriteGroupSize, ResolverObject, ResolverResult,
    Services, SpriteGroup, SpriteGroupKind,
};
use crate::newgrf_callbacks::CallbackID;
use std::ptr;

/// The members of one deterministic group with one adjust and no range.
struct Group {
    size: DeterministicSpriteGroupSize,
    adjust: DeterministicSpriteGroupAdjust,
    default_result: DeterministicSpriteGroupResult,
}

#[allow(unsafe_code, reason = "a load of the test's live group")]
fn group<'a>(g: *const SpriteGroup) -> &'a Group {
    // SAFETY: Each group the tests pass is a live `Group`.
    unsafe { &*g.cast::<Group>() }
}
extern "C" fn kind(_: *const SpriteGroup) -> u8 {
    SpriteGroupKind::DETERMINISTIC.0
}
extern "C" fn var_scope(_: *const SpriteGroup) -> u8 {
    0
}
extern "C" fn size(g: *const SpriteGroup) -> u8 {
    group(g).size.0
}
#[allow(unsafe_code, reason = "a store to the evaluator's length")]
extern "C" fn adjusts(
    g: *const SpriteGroup,
    len: *mut usize,
) -> *const DeterministicSpriteGroupAdjust {
    // SAFETY: The evaluator passes its own length.
    unsafe { len.write(1) };
    &raw const group(g).adjust
}
extern "C" fn default_result(g: *const SpriteGroup) -> *const DeterministicSpriteGroupResult {
    &raw const group(g).default_result
}
#[allow(unsafe_code, reason = "a store to the evaluator's length")]
extern "C" fn ranges(
    _: *const SpriteGroup,
    len: *mut usize,
) -> *const DeterministicSpriteGroupRange {
    // SAFETY: The evaluator passes its own length.
    unsafe { len.write(0) };
    ptr::NonNull::dangling().as_ptr()
}

/// The table of a group whose scope is the base class's: only the leaves of a deterministic
/// group, and no profiler.
const TABLE: Services = Services {
    adjusts,
    default_result,
    deterministic_var_scope: var_scope,
    kind,
    ranges,
    size,
    ..super::TEST_TABLE
};

/// A group of `size` whose one adjust adds `callback_param1` (variable 0x10), halved by a
/// division, to the last value, and whose default result is the calculated value.
fn halving_group(size: DeterministicSpriteGroupSize) -> Group {
    Group {
        size,
        adjust: DeterministicSpriteGroupAdjust {
            operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_ADD,
            r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_DIV,
            variable: 0x10,
            parameter: 0,
            shift_num: 0,
            and_mask: 0xFFFF_FFFF,
            add_val: 0,
            divmod_val: 2,
            subroutine: ptr::null(),
        },
        default_result: DeterministicSpriteGroupResult {
            calculated_result: true,
            group: ptr::null(),
        },
    }
}

/// Resolve `group` as the root of a record with no file whose `callback_param1` is `param1`.
#[allow(unsafe_code, reason = "resolves a live stack record")]
fn resolve(group: &Group, param1: u32) -> (ResolverResult, u32) {
    let mut ro = ResolverObject::new(ptr::null(), CallbackID(0x123), param1, 0);
    ro.root_spritegroup = ptr::from_ref(group).cast();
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
    let _temp_store = super::temp_store_lock();
    let group = halving_group(DeterministicSpriteGroupSize::DSG_SIZE_WORD);
    assert_eq!(
        resolve(&group, 0x0001_8005),
        (ResolverResult::CallbackResult(0x4003), 0xC003)
    );
}

/// `DeterministicSpriteGroup::Resolve`'s `default: NOT_REACHED()` over a size outside the
/// three: a size of 3 ends at the native unreachable path, in a child whose bound
/// `NOT_REACHED` writes a marker and exits.
#[test]
#[allow(unsafe_code, reason = "binds the child's policy")]
fn invalid_size_is_not_reached() {
    const NAME: &str = "newgrf_spritegroup::tests::invalid_size_is_not_reached";
    const EXIT: i32 = 88;
    const MARKER: &str = "newgrf_spritegroup test: DeterministicSpriteGroup reached NOT_REACHED";
    extern "C" fn not_reached() {
        eprintln!("{MARKER}");
        std::process::exit(EXIT);
    }
    extern "C" fn abort_on_failure(condition: bool) {
        if !condition {
            std::process::abort();
        }
    }
    if crate::services_assert::isolate_test_ends(NAME, EXIT, MARKER) {
        return;
    }
    // `assert_with` reads only `assertions` of the bound map statics.
    let map = Box::leak(Box::new(crate::map_func::MapStatics {
        base: ptr::null(),
        extended: ptr::null(),
        size: ptr::null(),
        log_x: ptr::null(),
        log_y: ptr::null(),
        assertions: true,
    }));
    let shared = Box::leak(Box::new(crate::services::Services {
        map,
        not_reached,
        ..crate::test_tables::SHARED
    }));
    // SAFETY: The leaked map statics live through the child's last assertion.
    unsafe { crate::services_assert::bind_test_policy(abort_on_failure, shared) };
    let group = halving_group(DeterministicSpriteGroupSize(3));
    let _ = resolve(&group, 0x0001_8005);
    // Reaching this line would mean the unreachable path returned.
    std::process::exit(0);
}

/// What the table's division slots return in place of the native trap.
const QUOTIENT: i32 = 0x5EED;
const REMAINDER: i32 = 0x5EE0;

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
        #[allow(
            clippy::cast_sign_loss,
            reason = "the original's int result returned as U"
        )]
        let byte = u32::from(returned as u32 as u8);
        assert_eq!(eval::<(u8, i8)>(&a, 7, 0x100), (byte, vec![(slot, 7, 0)]));
        assert_eq!(eval::<(u8, i8)>(&a, 7, 0), (7, vec![]));
        #[allow(
            clippy::cast_sign_loss,
            reason = "the original's int result returned as U"
        )]
        let word = u32::from(returned as u32 as u16);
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
#[allow(
    clippy::cast_sign_loss,
    reason = "the original's int values as uint32_t"
)]
fn int32_min_by_minus_one_divides_natively() {
    use DeterministicSpriteGroupAdjustOperation as Op;
    use DeterministicSpriteGroupAdjustType as Type;
    const MIN: u32 = i32::MIN as u32;
    const MINUS_ONE: u32 = u32::MAX;
    for (r#type, slot, returned) in [
        (Type::DSGA_TYPE_DIV, "divide", QUOTIENT),
        (Type::DSGA_TYPE_MOD, "remainder", REMAINDER),
    ] {
        let rst = adjust(Op::DSGA_OP_RST, r#type, MINUS_ONE);
        assert_eq!(
            eval::<(u32, i32)>(&rst, 0, MIN),
            (returned as u32, vec![(slot, i32::MIN, -1)])
        );
        let rst = adjust(Op::DSGA_OP_RST, r#type, 1);
        let rust = if r#type == Type::DSGA_TYPE_DIV {
            MIN
        } else {
            0
        };
        assert_eq!(eval::<(u32, i32)>(&rst, 0, MIN), (rust, vec![]));
    }
    for (op, slot, returned) in [
        (Op::DSGA_OP_SDIV, "divide", QUOTIENT),
        (Op::DSGA_OP_SMOD, "remainder", REMAINDER),
    ] {
        let a = adjust(op, Type::DSGA_TYPE_NONE, 0);
        assert_eq!(
            eval::<(u32, i32)>(&a, MIN, MINUS_ONE),
            (returned as u32, vec![(slot, i32::MIN, -1)])
        );
        let rust = if op == Op::DSGA_OP_SDIV { MIN } else { 0 };
        assert_eq!(eval::<(u32, i32)>(&a, MIN, 1), (rust, vec![]));
    }
}
