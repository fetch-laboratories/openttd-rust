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
    // A canal's random bits are those of its water tile.
    let tile = crate::tile_type::TileIndex::from_base(9);
    let mut map = crate::map_func::fixture::TestMap::new(3, 3);
    map.set_tile_type(tile, crate::tile_type::TileType::MP_WATER);
    map.set_m4(tile, 0b0110);
    let world = crate::map_func::World::new(map.shared());
    let canal = crate::newgrf_canal::CanalScopeResolver {
        tile,
        world: &world,
    };
    crate::services_assert::bind_test_services(map.shared(), true);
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
        ro.scopes.default_scope.scope_class = super::ScopeClass::CANAL;
        ro.scopes.default_scope.data.canal = (&raw const canal).cast();
        // SAFETY: The record, its scopes and its leaked groups are live for the call.
        let result = unsafe { ResolverObject::do_resolve(&TABLE, &raw mut ro) };
        assert_eq!(
            (result, ro.reseed),
            (ResolverResult::CallbackResult(outcome), [reseed, 0, 0]),
            "bit {lowest_randbit}"
        );
    }
}

/// Exact `OpenTTD` 15.3 reference digests for `DeterministicSpriteGroup` range searches (4-range
/// linear vs 5-range binary).
#[expect(unsafe_code, reason = "resolves live stack deterministic groups")]
fn check_common_action2_ranges(table: &Services, ro: &mut ResolverObject) {
    use super::DeterministicSpriteGroupRange;
    use super::test_groups::{callback, read};

    let error_cb = callback(417);
    let mut ranges = DeterministicSpriteGroup {
        adjusts: NativeVec::from_vec(vec![read(0x10, 0)]),
        default_result: DeterministicSpriteGroupResult {
            calculated_result: false,
            group: error_cb,
        },
        ..super::parent_scope_group()
    };
    ranges.var_scope = super::VarSpriteGroupScope::VSG_SCOPE_SELF;
    let mut ranges_digest = 0_u64;
    for count in [4_u32, 5] {
        let entries: Vec<_> = (0..count)
            .map(|i| DeterministicSpriteGroupRange {
                result: DeterministicSpriteGroupResult {
                    calculated_result: false,
                    group: callback(100 + u16::try_from(i).unwrap()),
                },
                low: i * 3,
                high: i * 3 + 1,
            })
            .collect();
        ranges.ranges = NativeVec::from_vec(entries);
        ro.root_spritegroup = &raw const ranges.base;
        for value in 0..=count * 3 {
            ro.callback_param1 = value;
            // SAFETY: Live stack resolver and group.
            let res =
                unsafe { ResolverObject::resolve_callback(table, ro, super::RegisterSpan::EMPTY) };
            let expected = if value / 3 < count && value % 3 <= 1 {
                100 + u16::try_from(value / 3).unwrap()
            } else {
                417
            };
            assert_eq!(res, expected, "count={count} value={value}");
            ranges_digest = ranges_digest
                .wrapping_mul(31337)
                .wrapping_add(u64::from(res));
        }
    }
    assert_eq!(ranges_digest, 332_373_848_283_007_611);
}

/// Exact `OpenTTD` 15.3 reference digest for the full arithmetic matrix (3 widths × 3 adjust
/// types × 23 ops × 7 pairs), plus `shift_num = 31`.
#[expect(unsafe_code, reason = "resolves live stack deterministic groups")]
fn check_common_action2_arithmetic(table: &Services, ro: &mut ResolverObject) {
    use super::test_groups::read;
    use DeterministicSpriteGroupAdjustOperation as Op;
    use DeterministicSpriteGroupAdjustType as Type;
    use DeterministicSpriteGroupSize as Size;

    let mut arithmetic = super::parent_scope_group();
    arithmetic.var_scope = super::VarSpriteGroupScope::VSG_SCOPE_SELF;
    let mut arith_digest = 0_u64;
    for size in [
        Size::DSG_SIZE_BYTE,
        Size::DSG_SIZE_WORD,
        Size::DSG_SIZE_DWORD,
    ] {
        arithmetic.size = size;
        let mask = match size {
            Size::DSG_SIZE_BYTE => u32::from(u8::MAX),
            Size::DSG_SIZE_WORD => u32::from(u16::MAX),
            _ => u32::MAX,
        };
        let pairs = [
            (0x7F, 0x80),
            (u32::MAX, 0),
            (0x8000_0000, 0xFFFF_FFFD),
            (123, 31),
            (0xFFFF, 0x1001),
            (mask >> 1, 1),
            ((mask >> 1) + 1, 3),
        ];
        for r#type in 0..=2_u8 {
            for op in 0..=22_u8 {
                for (last, value) in pairs {
                    ro.callback_param1 = value;
                    ro.callback_param2 = last;
                    let a = DeterministicSpriteGroupAdjust {
                        operation: Op::from_underlying(op),
                        r#type: Type::from_underlying(r#type),
                        variable: 0x10,
                        parameter: 0,
                        shift_num: 0,
                        and_mask: mask,
                        add_val: 127,
                        divmod_val: 3,
                        subroutine: ptr::null(),
                    };
                    arithmetic.adjusts = NativeVec::from_vec(vec![read(0x18, 0), a]);
                    ro.root_spritegroup = &raw const arithmetic.base;
                    // SAFETY: Live stack resolver and group.
                    let cb = unsafe {
                        ResolverObject::resolve_callback(table, ro, super::RegisterSpan::EMPTY)
                    };
                    arith_digest = arith_digest
                        .wrapping_mul(31337)
                        .wrapping_add(u64::from(cb))
                        .wrapping_add(u64::from(ro.last_value));
                }
            }
        }
    }
    assert_eq!(arith_digest, 8_260_056_189_246_998_926);

    ro.callback_param1 = u32::MAX;
    let shifted = DeterministicSpriteGroupAdjust {
        shift_num: 31,
        ..read(0x10, 0)
    };
    arithmetic.size = Size::DSG_SIZE_DWORD;
    arithmetic.adjusts = NativeVec::from_vec(vec![shifted]);
    ro.root_spritegroup = &raw const arithmetic.base;
    // SAFETY: Live stack resolver and group.
    let shifted_cb =
        unsafe { ResolverObject::resolve_callback(table, ro, super::RegisterSpan::EMPTY) };
    assert_eq!(shifted_cb, 1);
}

/// Helper: verify `RealSpriteGroup` fallbacks, non-callback/null `0x7E`, and `0x7F` param/null-file.
#[expect(unsafe_code, reason = "resolves live stack resolvers and groups")]
fn check_real_and_param_groups(table: &Services, grf: &crate::newgrf::GRFFile) {
    use super::test_groups::{calculated, call, read, real, result};
    use super::{RegisterSpan, TileLayoutSpriteGroup, VarSpriteGroupScope};

    let sprite = result(17, 1);
    let layout = std::ptr::from_ref(crate::test_kit::leak(TileLayoutSpriteGroup::new(
        SpriteGroup::of::<TileLayoutSpriteGroup>(SpriteGroupID::Invalid),
    )))
    .cast::<SpriteGroup>();
    let mut base = ResolverObject::new(grf, CallbackID::CBID_NO_CALLBACK, 0, 0);
    base.root_spritegroup = real(&[], &[]);
    // SAFETY: Live stack resolver.
    let empty_res = unsafe { ResolverObject::do_resolve(table, &raw mut base) };
    assert_eq!(empty_res, ResolverResult::Monostate);
    base.root_spritegroup = real(&[], &[sprite]);
    // SAFETY: As above.
    let loading_res = unsafe { ResolverObject::do_resolve(table, &raw mut base) };
    assert_eq!(loading_res, ResolverResult::ResultSpriteGroup(sprite));
    base.root_spritegroup = real(&[layout], &[sprite]);
    // SAFETY: As above.
    let loaded_res = unsafe { ResolverObject::do_resolve(table, &raw mut base) };
    assert_eq!(loaded_res, ResolverResult::TileLayoutSpriteGroup(layout));
    for sub in [sprite, ptr::null()] {
        base.root_spritegroup = calculated(
            VarSpriteGroupScope::VSG_SCOPE_SELF,
            vec![call(sub)],
            ptr::null(),
        );
        // SAFETY: As above.
        let sub_cb =
            unsafe { ResolverObject::resolve_callback(table, &raw mut base, RegisterSpan::EMPTY) };
        assert_eq!(sub_cb, 0x7FFF);
    }
    assert_eq!(base.last_value, u32::from(u16::MAX));
    let read_param = calculated(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![read(0x7F, 0)],
        ptr::null(),
    );
    base.root_spritegroup = read_param;
    // SAFETY: As above.
    let param_cb =
        unsafe { ResolverObject::resolve_callback(table, &raw mut base, RegisterSpan::EMPTY) };
    assert_eq!(param_cb, 0x3A98);
    assert_eq!(base.last_value, 0xFEDC_BA98);
    let mut no_file = ResolverObject::new(ptr::null(), CallbackID::CBID_NO_CALLBACK, 0, 0);
    no_file.root_spritegroup = read_param;
    // SAFETY: As above.
    let no_file_cb =
        unsafe { ResolverObject::resolve_callback(table, &raw mut no_file, RegisterSpan::EMPTY) };
    assert_eq!(no_file_cb, 0);
}

/// Helper: verify `RandomizedSpriteGroup` `ANY`/`ALL`/0-trigger multi-scope reseed masks with zero RNG draws.
#[expect(unsafe_code, reason = "resolves live stack resolvers and groups")]
fn check_randomized_reseed(table: &Services, grf: &crate::newgrf::GRFFile) {
    use super::test_groups::{calculated, call, callback, randomized_by};
    use super::{
        RandomizedSpriteGroup, RandomizedSpriteGroupCompareMode, RegisterSpan, VarSpriteGroupScope,
    };
    use crate::random_func::testing::GAME;

    let outcomes = [200, 201, 202, 203].map(callback);
    GAME.set(1, 2);
    for mode in [
        RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
        RandomizedSpriteGroupCompareMode::RSG_CMP_ALL,
    ] {
        let rand = randomized_by(mode, 3, 2, &outcomes);
        for waiting in [0_u32, 1, 3] {
            let mut trig = ResolverObject::new(grf, CallbackID::CBID_RANDOM_TRIGGER, 0, 0);
            trig.root_spritegroup = rand;
            trig.waiting_random_triggers = waiting;
            // SAFETY: Live stack resolver.
            let _ = unsafe { ResolverObject::do_resolve(table, &raw mut trig) };
            let matched = if mode == RandomizedSpriteGroupCompareMode::RSG_CMP_ANY {
                waiting != 0
            } else {
                waiting == 3
            };
            assert_eq!(trig.used_random_triggers, if matched { waiting } else { 0 });
            assert_eq!(trig.reseed[0], if matched { 12 } else { 0 });
        }
    }
    let mut r_self = RandomizedSpriteGroup::new(SpriteGroup::of::<RandomizedSpriteGroup>(
        SpriteGroupID::Invalid,
    ));
    r_self.cmp_mode = RandomizedSpriteGroupCompareMode::RSG_CMP_ALL;
    r_self.triggers = 0;
    r_self.lowest_randbit = 2;
    r_self.groups = NativeVec::from_vec(outcomes.to_vec());
    let mut trig = ResolverObject::new(grf, CallbackID::CBID_RANDOM_TRIGGER, 0, 0);
    trig.root_spritegroup = &raw const r_self.base;
    // SAFETY: As above.
    let _ = unsafe { ResolverObject::do_resolve(table, &raw mut trig) };
    assert_eq!(trig.reseed[0], 12);
    r_self.lowest_randbit = 6;
    // SAFETY: As above.
    let _ = unsafe { SpriteGroup::resolve(table, &raw const r_self.base, &raw mut trig, false) };
    assert_eq!(trig.reseed[0], 204);
    r_self.var_scope = VarSpriteGroupScope::VSG_SCOPE_PARENT;
    r_self.lowest_randbit = 8;
    // SAFETY: As above.
    let _ = unsafe { SpriteGroup::resolve(table, &raw const r_self.base, &raw mut trig, false) };
    assert_eq!((trig.reseed[0], trig.reseed[1]), (204, 768));
    trig.root_spritegroup = calculated(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![call(&raw const r_self.base)],
        ptr::null(),
    );
    // SAFETY: As above.
    let sub_cb =
        unsafe { ResolverObject::resolve_callback(table, &raw mut trig, RegisterSpan::EMPTY) };
    assert_eq!(sub_cb, 200);
    assert_eq!((trig.reseed[0], trig.reseed[1]), (0, 768));
    assert_eq!(GAME.taken(), 0);
}

/// Helper: verify nested `0x7E` procedure register/`last_value`/PSA sharing, top-level clearing,
/// and unavailable-variable `error_group`/`CALLBACK_FAILED`.
#[expect(unsafe_code, reason = "resolves live stack resolver and groups")]
fn check_procedure_and_unavailable(
    table: &Services,
    ro: &mut ResolverObject,
    psa: crate::newgrf_storage::PersistentStorageRef,
) {
    use super::test_groups::{adjust as adj, calculated, call, callback, read};
    use super::{RegisterSpan, VarSpriteGroupScope, get_register};
    use crate::newgrf_callbacks::CALLBACK_FAILED;
    use DeterministicSpriteGroupAdjustOperation as Op;

    let procedure = calculated(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![
            adj(Op::DSGA_OP_RST, 0x1A, 0, u32::MAX),
            adj(Op::DSGA_OP_STO, 0x1A, 0, 0x100),
            read(0x10, 0),
            adj(Op::DSGA_OP_STO, 0x1A, 0, 14),
            adj(Op::DSGA_OP_STOP, 0x1A, 0, 15),
        ],
        ptr::null(),
    );
    ro.root_spritegroup = calculated(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![
            read(0x18, 0),
            DeterministicSpriteGroupAdjust {
                operation: Op::DSGA_OP_ADD,
                ..call(procedure)
            },
            adj(Op::DSGA_OP_RST, 0x7B, 0x7D, u32::MAX),
            adj(Op::DSGA_OP_ADD, 0x1C, 0, u32::MAX),
            adj(Op::DSGA_OP_STO, 0x1A, 0, 0x100),
        ],
        ptr::null(),
    );
    let mut regs = [-7_i32; 1];
    // SAFETY: Live stack resolver and town scope.
    let cb =
        unsafe { ResolverObject::resolve_callback(table, ro, RegisterSpan::from(&mut regs[..])) };
    assert_eq!(
        (
            cb,
            regs[0],
            ro.last_value,
            get_register(14),
            psa.get_value(15)
        ),
        (10, 0x1_000A, 0x1_000A, 0x8005, 0x8005)
    );

    let read14 = calculated(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![read(0x7D, 14)],
        ptr::null(),
    );
    // SAFETY: Live stack resolver and group.
    let nested = unsafe { SpriteGroup::resolve(table, read14, ro, false) };
    assert_eq!(nested, ResolverResult::CallbackResult(5));
    assert_eq!(ro.last_value, 0x8005);
    ro.root_spritegroup = read14;
    // SAFETY: As above.
    let cleared = unsafe { ResolverObject::resolve_callback(table, ro, RegisterSpan::EMPTY) };
    assert_eq!(cleared, 0);
    assert_eq!(get_register(14), 0);

    for (err_group, expected) in [(callback(417), 417), (ptr::null(), CALLBACK_FAILED)] {
        ro.root_spritegroup = calculated(
            VarSpriteGroupScope::VSG_SCOPE_SELF,
            vec![read(0xFF, 0)],
            err_group,
        );
        // SAFETY: As above.
        let got = unsafe { ResolverObject::resolve_callback(table, ro, RegisterSpan::EMPTY) };
        assert_eq!(got, expected);
    }
}

/// Complete `CommonAction2` semantics: exact `OpenTTD` 15.3 range & arithmetic digests, nested
/// `0x7E` procedure register/`last_value`/PSA sharing vs top-level `DoResolve` clearing,
/// `0x7B`/`0x7D`/`0x7F`/null-file & unavailable-variable `error_group`/`CALLBACK_FAILED`,
/// `RealSpriteGroup` loaded/loading fallback, and `RandomizedSpriteGroup` `ANY`/`ALL`/0-trigger
/// multi-scope reseed masks with zero RNG draws.
#[test]
#[expect(unsafe_code, reason = "resolves live stack resolvers and groups")]
fn common_action2_arithmetic_ranges_procedures_indirect_real_and_reseed() {
    use super::ScopeClass;
    use crate::newgrf::{GRFFile, GrfSpecFeature};
    use crate::newgrf_storage::evidence_tests::fixture::TestStorages;

    let storages = TestStorages::new();
    let towns = crate::town::record::fixture::TestTowns::new();
    let town = towns.add_at(0, |t| t.xy = crate::tile_type::TileIndex::from_base(12));
    let mut grf = GRFFile::new();
    grf.grfid = 0x3931_2345;
    grf.param = NativeVec::from_vec(vec![0xFEDC_BA98]);
    let psa = storages.add(grf.grfid, GrfSpecFeature::GSF_FAKE_TOWNS, 12);
    // SAFETY: Test-owned live town.
    unsafe { (*town).psa_list = NativeVec::from_vec(vec![psa.as_ptr()]) };
    let town_services = crate::town::resolver::ResolverServices {
        shared: &crate::test_tables::SHARED,
        ..crate::town::resolver::ResolverServices::TEST_TABLE
    };
    let table = TABLE
        .with_shared(&crate::test_tables::SHARED)
        .with_house(&raw const town_services);
    let saved_town_reg = crate::town::resolver::exchange(&raw const town_services);
    let town_scope = crate::town::resolver::TownScope::new(town, false);

    let mut ro = ResolverObject::new(&raw const grf, CallbackID::CBID_NO_CALLBACK, 0x8005, 9);
    ro.scopes.default_scope.scope_class = ScopeClass::TOWN;
    ro.scopes.default_scope.data.town = (&raw const town_scope).cast();

    check_procedure_and_unavailable(&table, &mut ro, psa);
    check_common_action2_ranges(&table, &mut ro);
    check_common_action2_arithmetic(&table, &mut ro);
    check_real_and_param_groups(&table, &grf);
    check_randomized_reseed(&table, &grf);

    // SAFETY: Clear psa_list before teardown and restore registry.
    unsafe { (*town).psa_list = NativeVec::new() };
    crate::town::resolver::exchange(saved_town_reg);
}

/// The profiler gets no feature and no item from the base class and from a road stop's.
#[test]
#[expect(unsafe_code, reason = "asks a live stack record")]
fn a_class_without_a_debug_id_answers_the_base_class_values() {
    let s = &super::TEST_TABLE;
    for class in [super::ResolverClass::BASE, super::ResolverClass::ROAD_STOP] {
        let mut ro = ResolverObject::new(ptr::null(), CallbackID::from_underlying(0), 0, 0);
        ro.scopes.resolver_class = class;
        // SAFETY: The record is live, and neither class asked here reaches a scope's state.
        let answers = unsafe {
            (
                ResolverObject::get_feature(s, &raw const ro),
                ResolverObject::get_debug_id(s, &raw const ro),
            )
        };
        assert_eq!((answers.0.to_underlying(), answers.1), (0xFF, 0));
    }
}
