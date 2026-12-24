/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `CheckIfCallBackAllowsCreation` and `PerformIndustryTileSlopeCheck`: what the `NewGRF`
//! checks of a proposed industry read, over production sprite groups, and what each answer
//! means to files of version 6 to 8.
#![deny(unsafe_code)]

use super::{IndustryCandidate, TransactionContext, engine};
use crate::cargo_type::CargoType;
use crate::company_type::Owner;
use crate::economy_type::ExpensesType;
use crate::industry::resolver::ResolverServices;
use crate::industry::{Services, TransactionServices};
use crate::industry_type::{IndustryGfx, IndustryType};
use crate::industrytype::{
    IndustrySpec, IndustryTileSpec, NativeVec, get_industry_spec, get_industry_tile_spec,
};
use crate::map_func::fixture::TestMap;
use crate::newgrf::GRFFile;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_commons::StandardSpriteGroup;
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::newgrf_spritegroup::{
    self, DeterministicSpriteGroup, DeterministicSpriteGroupAdjust,
    DeterministicSpriteGroupAdjustOperation as Operation, DeterministicSpriteGroupAdjustType,
    DeterministicSpriteGroupResult, ResolverObject, ResolverResult, ResultValue, SpriteGroup,
    VarSpriteGroupScope,
};
use crate::services::CommandCost;
use crate::strings_type::StringID;
use crate::table::strings::STR_ERROR_SITE_UNSUITABLE;
use crate::test_kit::{FAKE_COMMAND_COSTS, FakeCost, RecordedCost, leak};
use crate::test_tables as tables;
use crate::tile_type::{TileIndex, TileType};
use std::cell::{Cell, RefCell};
use std::ptr;

const KIND: IndustryType = IndustryType::from_base(7);
const GFX: IndustryGfx = IndustryGfx::from_base(8);
/// The industry's north tile and the tile of the shape check, (59, 1) and (8, 7).
const NORTH: TileIndex = TileIndex::from_base(123);
const PART: TileIndex = TileIndex::from_base(456);
/// `GetRelativePosition` of `PART` from `NORTH`: x is -51 and y 6, in 8 and 4 bits.
const RELATIVE: u32 = 0x006D_06CD;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static ANSWER: Cell<u16> = const { Cell::new(0) };
    static GROUPS: Cell<*const newgrf_spritegroup::Services> = const { Cell::new(ptr::null()) };
    static CALLBACKS: RefCell<Vec<CallbackID>> = const { RefCell::new(Vec::new()) };
    /// Each location result: the answer, the first registers, the file and the default error.
    static RESULTS: RefCell<Vec<LocationResult>> = const { RefCell::new(Vec::new()) };
}
type LocationResult = (u16, [u32; 6], *const GRFFile, StringID);

extern "C" fn sprite_groups() -> *const newgrf_spritegroup::Services {
    GROUPS.get()
}
/// The end of both chains: the case's answer.
#[expect(unsafe_code, reason = "reads the live object being resolved")]
unsafe extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator's live object; one field-sized load.
    CALLBACKS.with_borrow_mut(|c| c.push(unsafe { (*ro).callback }));
    newgrf_spritegroup::set_register(0x103, 456);
    match ANSWER.get() {
        CALLBACK_FAILED => ResolverResult::Monostate,
        value => ResolverResult::CallbackResult(value),
    }
    .into()
}
/// `GetErrorMessageFromLocationCallbackResult`: record its arguments; a cost of 789.
#[expect(unsafe_code, reason = "reads the caller's sixteen registers")]
extern "C" fn location_result(
    out: *mut CommandCost,
    result: u16,
    registers: *const i32,
    count: usize,
    file: *const GRFFile,
    default_error: StringID,
) {
    assert_eq!(count, 16);
    // SAFETY: The caller's sixteen registers, live for the call.
    let first = [0, 1, 2, 3, 4, 5].map(|i| unsafe { registers.add(i).read() }.cast_unsigned());
    RESULTS.with_borrow_mut(|r| r.push((result, first, file, default_error)));
    let construction = ExpensesType::EXPENSES_CONSTRUCTION.to_underlying();
    (FAKE_COMMAND_COSTS.expense_money)(out, construction, 789);
}
extern "C" fn commands() -> &'static crate::services::CommandServices {
    const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
        cost: &FAKE_COMMAND_COSTS,
        ..tables::COMMANDS
    };
    &COMMANDS
}
extern "C" fn command_post() -> &'static crate::command_post::Services {
    const POST: crate::command_post::Services = crate::command_post::Services {
        command: commands,
        network: tables::unreachable0,
        session: tables::unreachable0,
    };
    &POST
}

fn adjust(operation: Operation, variable: u8, and_mask: u32) -> DeterministicSpriteGroupAdjust {
    DeterministicSpriteGroupAdjust {
        operation,
        r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
        variable,
        parameter: 0,
        shift_num: 0,
        and_mask,
        add_val: 0,
        divmod_val: 0,
        subroutine: ptr::null(),
    }
}
/// A leaked group of `scope` that stores each variable into its register, then ends in `next`.
fn stores(
    scope: VarSpriteGroupScope,
    stores: &[(u8, u32)],
    next: *const SpriteGroup,
) -> *const SpriteGroup {
    let mut group = newgrf_spritegroup::parent_scope_group();
    group.var_scope = scope;
    for &(variable, register) in stores {
        group
            .adjusts
            .push(adjust(Operation::DSGA_OP_RST, variable, u32::MAX));
        group
            .adjusts
            .push(adjust(Operation::DSGA_OP_STO, 0x1A, register));
    }
    group.default_result = DeterministicSpriteGroupResult {
        calculated_result: false,
        group: next,
    };
    let group: &'static DeterministicSpriteGroup = leak(group);
    &raw const group.base
}

/// The specs of `KIND` and `GFX` before the test, restored when dropped.
struct Specs(Option<(IndustrySpec, IndustryTileSpec)>);
impl Specs {
    /// Give both specs their groups, for a proposed industry and a finished one alike.
    #[expect(unsafe_code, reason = "changes the specs under GLOBAL_LOCK")]
    fn install(
        location: *const SpriteGroup,
        shape: *const SpriteGroup,
        file: *mut GRFFile,
    ) -> Self {
        let slots = [StandardSpriteGroup::Default, StandardSpriteGroup::Purchase]
            .map(|g| usize::try_from(g.to_underlying()).unwrap());
        let (spec, tile) = (get_industry_spec(KIND), get_industry_tile_spec(GFX));
        // SAFETY: The process-wide tables' entries, serialized by the caller's lock.
        unsafe {
            let saved = ((*spec).clone(), (*tile).clone());
            for slot in slots {
                (*spec).grf_prop.props.spritegroups[slot] = location;
                (*tile).grf_prop.props.spritegroups[slot] = shape;
            }
            (*spec).layouts = NativeVec::new();
            (*spec).produced_cargo = [CargoType::INVALID_CARGO.base(); 16];
            (*spec).accepts_cargo = [CargoType::INVALID_CARGO.base(); 16];
            (*tile).grf_prop.props.grffile = file.cast();
            (*tile).slopes_refused = 0;
            Self(Some(saved))
        }
    }
}
impl Drop for Specs {
    #[expect(unsafe_code, reason = "restores the specs under GLOBAL_LOCK")]
    fn drop(&mut self) {
        let (spec, tile) = self.0.take().expect("the saved specs");
        // SAFETY: As in `install`.
        unsafe {
            *get_industry_spec(KIND) = spec;
            *get_industry_tile_spec(GFX) = tile;
        }
    }
}

/// The production table over `shared`, whose resolver and sprite-group tables it installs.
fn install_tables(shared: &'static crate::services::Services) -> &'static Services {
    let resolver: &'static ResolverServices = leak(ResolverServices {
        shared,
        ..tables::INDUSTRY_RESOLVER
    });
    let mut global = crate::newgrf::TEST_TABLE;
    global.shared = shared;
    GROUPS.set(leak(
        newgrf_spritegroup::native_table(answer)
            .with_industry(resolver)
            .with_global(leak(global)),
    ));
    leak(Services {
        resolver,
        shared,
        ..Services::TEST_TABLE
    })
}
/// The location check's group and the shape check's, each of which stores what it reads.
fn groups() -> (*const SpriteGroup, *const SpriteGroup) {
    let end = newgrf_spritegroup::native_group();
    let own = VarSpriteGroupScope::VSG_SCOPE_SELF;
    let parent = stores(VarSpriteGroupScope::VSG_SCOPE_PARENT, &[(0xA7, 0x104)], end);
    let location = stores(
        own,
        &[
            (0x80, 0x100),
            (0x8F, 0x101),
            (0x86, 0x102),
            (0xA7, 0x104),
            (0x18, 0x105),
        ],
        end,
    );
    let shape = stores(own, &[(0x18, 0x100), (0x43, 0x101)], parent);
    (location, shape)
}
/// The transaction context over `production` and a map of 64 by 64 tiles.
fn context(production: &'static Services) -> &'static TransactionContext {
    let transaction = leak(TransactionServices {
        set_company: tables::unreachable1,
        ignore_restrictions: tables::unreachable0,
        local_company: tables::unreachable0,
    });
    leak(TransactionContext {
        map: crate::industry::Map {
            size_x: 64,
            size_y: 64,
            landscape: 0,
        },
        production,
        generation: ptr::null(),
        construction: ptr::null(),
        tiles: ptr::null(),
        command_checks: ptr::null(),
        costs: ptr::null(),
        transaction,
    })
}
/// The layout index, of which the location check reads the low 8 bits.
const LAYOUT: u16 = 0x102;
fn candidate(creation_type: IndustryAvailabilityCallType) -> IndustryCandidate {
    IndustryCandidate {
        tile: NORTH,
        kind: KIND,
        layout_index: LAYOUT.into(),
        initial_random_bits: 0xABCD,
        founder: Owner::from_base(2),
        creation_type,
    }
}

/// The location check reads its tile, its layout in 8 bits, the seed, the founder and the
/// creation type; the shape check reads the creation type over the layout, the tile's offset
/// from the industry and, in the parent scope, the founder. Both propose an industry of no
/// size, whose town is null here. No answer allows a location and leaves a shape to the
/// refused slopes. For a file below version 7 a shape's answer is a boolean; from there on,
/// and for a location always, it goes through the shared location result.
#[test]
#[expect(unsafe_code, reason = "runs the checks over the test's live context")]
fn a_proposed_industry_reads_and_answers_as_the_original() {
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _registers = newgrf_spritegroup::temp_store_lock();
    let _towns = crate::town::record::fixture::TestTowns::new();
    let mut map = TestMap::new(6, 6).with_shared(|s| {
        s.sprite_groups = sprite_groups;
        s.command_post = command_post;
        s.get_error_message_from_location_callback_result = location_result;
    });
    let shared: &'static crate::services::Services = leak(*map.shared());
    let production = install_tables(shared);
    let (location, shape) = groups();
    let file: *mut GRFFile = Box::into_raw(Box::new(GRFFile::new()));
    let _specs = Specs::install(location, shape, file);
    let context = context(production);
    let accepted = RecordedCost::default();
    let refused = RecordedCost {
        failed: true,
        error: STR_ERROR_SITE_UNSUITABLE,
        ..accepted
    };
    let charged = RecordedCost {
        cost: 789,
        expense: ExpensesType::EXPENSES_CONSTRUCTION,
        ..accepted
    };
    for result in [0, 1, CALLBACK_FAILED] {
        ANSWER.set(result);
        let out = FakeCost::new();
        // SAFETY: The test's live context and the call's own cost.
        unsafe { engine(context, out.as_ptr().cast()) }.check_if_call_back_allows_creation(
            &candidate(IndustryAvailabilityCallType::IACT_USERCREATION),
            0x1234_5678,
        );
        assert_eq!(CALLBACKS.take(), [CallbackID::CBID_INDUSTRY_LOCATION]);
        if result == CALLBACK_FAILED {
            assert_eq!((out.state(), RESULTS.take()), (accepted, vec![]));
        } else {
            let read = [123, 0x1234_5678, 2, 456, 2, 2];
            let expected = (result, read, ptr::null(), STR_ERROR_SITE_UNSUITABLE);
            assert_eq!((out.state(), RESULTS.take()), (charged, vec![expected]));
        }
        for (version, steep) in [6, 7, 8].into_iter().flat_map(|v| [(v, false), (v, true)]) {
            // SAFETY: The test's own file; one field-sized store.
            unsafe { (*file).grf_version = version };
            // Two steps from the north corner to the others make a steep slope.
            map.set_height(PART, if steep { 2 } else { 0 });
            let out = FakeCost::new();
            // SAFETY: As above.
            unsafe { engine(context, out.as_ptr().cast()) }.perform_industry_tile_slope_check(
                &candidate(IndustryAvailabilityCallType::IACT_PROSPECTCREATION),
                PART,
                get_industry_tile_spec(GFX),
                GFX,
            );
            assert_eq!(CALLBACKS.take(), [CallbackID::CBID_INDTILE_SHAPE_CHECK]);
            let (state, results) = (out.state(), RESULTS.take());
            match result {
                CALLBACK_FAILED => {
                    let expected = if steep { refused } else { accepted };
                    assert_eq!((state, results), (expected, vec![]));
                }
                _ if version < 7 => {
                    let expected = if result == 0 { refused } else { accepted };
                    assert_eq!((state, results), (expected, vec![]));
                }
                _ => {
                    assert_eq!((state, results.len()), (charged, 1));
                    let (value, read, from, error) = results[0];
                    let prospected = u32::from(
                        IndustryAvailabilityCallType::IACT_PROSPECTCREATION.to_underlying(),
                    );
                    assert_eq!(
                        (value, read[0], read[1], read[3], read[4]),
                        (
                            result,
                            prospected << 8 | u32::from(LAYOUT),
                            RELATIVE,
                            456,
                            2
                        )
                    );
                    assert_eq!(
                        (from, error),
                        (file.cast_const(), STR_ERROR_SITE_UNSUITABLE)
                    );
                }
            }
        }
    }
    assert_eq!(crate::industry::INDUSTRY_POOL.num_items(), 0);

    assert!(map.with_world(|w| w.is_tile_type(NORTH, TileType::MP_CLEAR)));
}
