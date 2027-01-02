/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Sign command evidence, separate from the production map callers.

use super::{
    CmdMoveSign, CmdPlaceSign, CmdRenameSign, Services, cmd_move_sign, cmd_place_sign,
    cmd_rename_sign, company_can_edit_sign,
};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::gfx_func::testing::take_invalid_rect;
use crate::industrytype::NativeVec;
use crate::landscape::remap_coords;
use crate::openttd::GameMode;
use crate::pool::PoolCore;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::signs_base::fixture::TestSigns;
use crate::signs_base::{SIGN_POOL, SignRef, iterate_signs};
use crate::signs_type::SignID;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::viewport::kdtree::ItemID;
use crate::viewport::testing::signs_in_tree;
use crate::window::installed::{NO_WINDOWS, RustWindows, install as install_windows};
use crate::window_func::testing::Effect;
use crate::window_type::{WindowClass, WindowNumber};
use crate::zoom_type::ZOOM_BASE;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Mutex;

/// The members of the live sign a leaf call observes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Record {
    /// `owner`.
    owner: Owner,
    /// `x`.
    x: i32,
    /// `y`.
    y: i32,
    /// `z`.
    z: i32,
    /// `sign.kdtree_valid`.
    kdtree_valid: bool,
    /// The center and the top of `sign`.
    position: (i32, i32),
    /// The first bytes of `name`.
    name: [u8; 4],
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// Each leaf call, with the sign's state when it was made.
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

/// One leaf or window call a command made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    /// `DeleteRenameSignWindow`, with the number of signs in the viewport tree.
    DeleteRenameSignWindow(SignID, Record, usize),
    /// A window call, with the number of live signs and the one sign, if its position is in the
    /// viewport tree.
    Window(Effect, usize, Option<Record>),
}

fn record(call: Call) {
    CALLS.with(|c| c.borrow_mut().push(call));
}
/// The members of the live sign `si`.
#[expect(unsafe_code, reason = "reads the live sign")]
fn state(si: SignRef) -> Record {
    // SAFETY: The live sign, which nothing changes during the read.
    let si = unsafe { &*si.0 };
    let mut name = [0; 4];
    let length = si.name.len().min(4);
    name[..length].copy_from_slice(&si.name[..length]);
    Record {
        owner: si.owner,
        x: si.x,
        y: si.y,
        z: si.z,
        kdtree_valid: si.sign.kdtree_valid,
        position: (si.sign.base.center, si.sign.base.top),
        name,
    }
}
/// The one sign of the viewport tree.
fn sign_in_tree() -> Option<Record> {
    match signs_in_tree()[..] {
        [] => None,
        [ItemID::Sign(id)] => Some(state(SignRef::get(id))),
        _ => unreachable!("one sign alone"),
    }
}
/// The function of the sign windows, which the command calls.
fn delete_rename_sign_window(index: SignID) {
    let si = SignRef::get_if_valid(index).expect("the sign is live until its window closed");
    let in_tree = signs_in_tree().len();
    record(Call::DeleteRenameSignWindow(index, state(si), in_tree));
}
static WINDOWS: RustWindows = RustWindows {
    delete_rename_sign_window,
    iconsole_gui_print: crate::news_func::testing::iconsole_gui_print,
    ..NO_WINDOWS
};
extern "C" fn no_error(_: *mut CommandCost, _: u32) {
    unreachable!("the commands succeed")
}

/// A shared table whose movement table reaches it back, over the map `install_map`
/// installs, with `_current_company` 3.
#[allow(
    unsafe_code,
    reason = "the test closes the cycle between its leaked shared and movement tables"
)]
fn shared() -> &'static crate::services::Services {
    crate::company_func::set_current_company(CompanyID::from_base(3));
    let shared = Box::into_raw(Box::new(crate::services::Services {
        ..crate::services::fixture()
    }));
    let movement = Box::leak(Box::new(crate::movement::MovementServices {
        shared: shared.cast_const(),
        ..crate::test_tables::MOVEMENT
    }));
    // SAFETY: The leaked table, written once before its only reference is formed.
    unsafe {
        (*shared).movement = &raw const *movement;
        &*shared
    }
}

/// A 4 by 4 map at height 2 of clear tiles and, at [`TILE`], the owned land that is object 0.
/// The corner east of `TILE`'s own is at height 3, so `GetSlopePixelZ` at `TILE`'s own corner
/// is 16 on owned land, whose height is its slope's, and 24 on another object. [`RAIL`] is
/// plain rail with the west and east corners at height 3 too, whose foundation is level
/// at that height.
fn install_map() {
    use crate::tile_type::TileType;
    install_windows(&WINDOWS);
    crate::map_func::fixture::install(2, 16, 16, true, |base, _| {
        for tile in base.iter_mut() {
            tile.height = 2;
        }
        base[6].height = 3;
        base[11].height = 3;
        base[14].height = 3;
        base[TILE.base() as usize].r#type = TileType::MP_OBJECT.to_underlying() << 4;
        let rail = &mut base[RAIL.base() as usize];
        rail.r#type = TileType::MP_RAILWAY.to_underlying() << 4;
        rail.m5 = 1; // `TRACK_BIT_X` of plain rail.
    });
}

fn take() -> Vec<Call> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

const COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
    error: no_error,
    ..crate::test_tables::COMMAND_COSTS
};
/// Tile (1, 1) of the 4 by 4 map: pixel (16, 16), height 16.
const TILE: TileIndex = TileIndex::from_base(5);
/// Tile (2, 2): pixel (32, 32), height 16 below its foundation and 24 on it.
const RAIL: TileIndex = TileIndex::from_base(10);
/// `_current_company`.
const COMPANY: CompanyID = CompanyID::from_base(3);
/// The owner of the sign a rename or move edits.
const OTHER: CompanyID = CompanyID::from_base(5);

/// The sign table of the leaves above.
fn recording_services() -> Services {
    Services {
        costs: &COSTS,
        shared: shared(),
    }
}
fn out() -> Cost<'static> {
    Cost(std::ptr::null_mut(), &COSTS)
}
fn execute() -> DoCommandFlags {
    DoCommandFlags::from_element(DoCommandFlag::Execute)
}
fn text(text: &'static str) -> ByteSpan {
    ByteSpan {
        data: text.as_ptr(),
        size: text.len(),
    }
}
/// `InvalidateWindowData(WC_SIGN_LIST, 0, data)`, with `signs` live signs and the one in the tree.
fn sign_list(data: i32, signs: usize, in_tree: Option<Record>) -> Call {
    Call::Window(
        Effect::InvalidateWindowData(
            WindowClass::WC_SIGN_LIST,
            WindowNumber::from_base(0),
            data,
            false,
        ),
        signs,
        in_tree,
    )
}
/// The sign of slot 7, the pool's one, with the members `before`.
fn install(signs: &TestSigns, before: Record) -> SignID {
    SIGN_POOL.clean();
    crate::viewport::kdtree::rebuild_viewport_kdtree(shared());
    add(signs, 7, before).index()
}
/// A sign in slot `index` with the members `before`.
fn add(signs: &TestSigns, index: u16, before: Record) -> SignRef {
    signs.add_at(index, |si| {
        si.owner = before.owner;
        (si.x, si.y, si.z) = (before.x, before.y, before.z);
        si.sign.kdtree_valid = before.kdtree_valid;
        (si.sign.base.center, si.sign.base.top) = before.position;
        si.name = NativeVec::from_vec(before.name.to_vec());
    })
}
/// The sign after `UpdateSignVirtCoord`.
fn updated(sign: Record) -> Record {
    let pt = remap_coords(sign.x, sign.y, sign.z);
    Record {
        kdtree_valid: true,
        position: (pt.x, pt.y - 6 * ZOOM_BASE),
        ..sign
    }
}
/// The sign after a placement on [`TILE`].
fn placed(owner: Owner) -> Record {
    Record {
        owner,
        x: 16,
        y: 16,
        z: 16,
        kdtree_valid: false,
        position: (0, 0),
        name: *b"Alph",
    }
}

/// `CmdPlaceSign`: the pool takes the lowest free slot, then the height is calculated, then the
/// sign is made with the deity as owner in the editor, else the current company, then
/// `UpdateVirtCoord`, then the sign list is invalidated with data 0.
fn check_place(s: &Services, editor: bool, tile: TileIndex, at: i32, z: i32) {
    let actor = if editor { Owner::OWNER_DEITY } else { COMPANY };
    SIGN_POOL.clean();
    crate::viewport::kdtree::rebuild_viewport_kdtree(shared());
    let cmd = CmdPlaceSign {
        tile,
        text: text("Alpha"),
    };
    let first = SignID::from_base(0);
    assert_eq!(cmd_place_sign(s, out(), execute(), cmd), first);
    let sign = updated(Record {
        x: at,
        y: at,
        z,
        ..placed(actor)
    });
    let expected = [sign_list(0, 1, Some(sign))];
    assert_eq!(take(), expected, "place, editor {editor}");
}

/// `CmdRenameSign` with a name: the name, then the owner outside the editor only, are stored
/// before `UpdateVirtCoord`, then the sign list is invalidated with data 1.
fn check_rename(signs: &TestSigns, editor: bool) {
    let cmd = CmdRenameSign {
        sign_id: install(signs, placed(OTHER)),
        text: text("Beta"),
    };
    cmd_rename_sign(out(), execute(), cmd);
    let renamed = Record {
        name: *b"Beta",
        ..placed(if editor { OTHER } else { COMPANY })
    };
    let expected = [sign_list(1, 1, Some(updated(renamed)))];
    assert_eq!(take(), expected, "rename, editor {editor}");
}

/// `CmdRenameSign` with an empty name: `MarkDirty`, the viewport index removal only while
/// `kdtree_valid` is set, the deletion, which closes the sign's rename window while the sign is
/// live, then the sign list is invalidated with data 0.
fn check_delete(signs: &TestSigns, editor: bool) {
    for valid in [true, false] {
        let before = Record {
            kdtree_valid: valid,
            ..placed(OTHER)
        };
        let sign_id = install(signs, before);
        if valid {
            let sign = SignRef::get(sign_id).sign();
            crate::viewport::kdtree::insert(ItemID::Sign(sign_id), &sign);
        }
        take_invalid_rect();
        let cmd = CmdRenameSign {
            sign_id,
            text: text(""),
        };
        cmd_rename_sign(out(), execute(), cmd);
        let expected = [
            Call::DeleteRenameSignWindow(sign_id, before, 0),
            sign_list(0, 0, None),
        ];
        assert_eq!(take(), expected, "delete, kdtree {valid}, editor {editor}");
        // The bevel's 2 pixels, half of them on each side, one more, and one for the edge.
        let marked = take_invalid_rect();
        assert_eq!((marked.left, marked.right), (10, 13), "kdtree {valid}");
    }
}

/// `CmdMoveSign`: `x`, `y` and `z`, and the owner outside the editor only, are stored before
/// `UpdateVirtCoord`; no window is invalidated.
fn check_move(s: &Services, signs: &TestSigns, editor: bool, tile: TileIndex, at: i32, z: i32) {
    let before = Record {
        owner: OTHER,
        x: 99,
        y: 99,
        z: 99,
        kdtree_valid: false,
        position: (0, 0),
        name: *b"Beta",
    };
    let cmd = CmdMoveSign {
        sign_id: install(signs, before),
        tile,
    };
    cmd_move_sign(s, out(), execute(), cmd);
    assert_eq!(take(), [], "move, editor {editor}");
    let moved = updated(Record {
        owner: if editor { OTHER } else { COMPANY },
        x: at,
        y: at,
        z,
        ..before
    });
    assert_eq!(sign_in_tree(), Some(moved), "move, editor {editor}");
}

#[test]
fn sign_commands_make_the_original_calls_in_order() {
    // Sequences written out from `signs_cmd.cpp`: `CmdPlaceSign`, `CmdRenameSign` with a
    // name and with an empty one, and `CmdMoveSign`, in a game and in the editor.
    let saved_mode = crate::session::game_mode();
    install_map();
    let objects = crate::object_base::fixture::TestObjects::new();
    objects.add(|o| o.r#type = crate::object_type::ObjectType::OBJECT_OWNED_LAND);
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(|effect| {
        record(Call::Window(*effect, SIGN_POOL.num_items(), sign_in_tree()));
    }));
    let signs = TestSigns::new();
    let s = recording_services();
    crate::viewport::testing::bind();
    crate::gfx_func::testing::watch_screen_of(640, 480);
    crate::viewport::testing::open_viewport(10);
    for editor in [false, true] {
        crate::session::set_game_mode(if editor {
            GameMode::GM_EDITOR
        } else {
            GameMode::GM_NORMAL
        });
        check_place(&s, editor, TILE, 16, 16);
        check_place(&s, editor, RAIL, 32, 24);
        check_rename(&signs, editor);
        check_delete(&signs, editor);
        check_move(&s, &signs, editor, TILE, 16, 16);
        check_move(&s, &signs, editor, RAIL, 32, 24);
    }
    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();
    crate::session::set_game_mode(saved_mode);
}

#[test]
fn ordinary_company_sign_is_editable_without_actor_or_mode_reads() {
    // Original 14ec60f248547d4d062a1160f0fc26d742319888, signs.cpp:
    // CompanyCanEditSign only inspects actor/mode for an OWNER_DEITY sign.
    // The native scenario retains this branch with real sign records and commands.
    let signs = TestSigns::new();
    let si = signs.add_at(0, |si| si.owner = CompanyID::from_base(0));
    crate::company_func::set_current_company(CompanyID::from_base(1));
    assert!(company_can_edit_sign(si));
}

static ERROR: Mutex<Option<u32>> = Mutex::new(None);
extern "C" fn error(_: *mut CommandCost, message: u32) {
    *ERROR.lock().unwrap() = Some(message);
}
fn span(text: &str) -> ByteSpan {
    ByteSpan {
        data: text.as_ptr(),
        size: text.len(),
    }
}
fn result(id: Option<SignID>) -> String {
    let error = ERROR.lock().unwrap().take();
    let mut output = format!(
        "{} {}",
        error.is_none(),
        error.unwrap_or(StringID::INVALID_STRING_ID.base())
    );
    if let Some(id) = id {
        write!(output, " {}", id.base()).unwrap();
    }
    output
}

/// Signs 0 and 2 alone are live after `command`, with every member as in `before`.
fn assert_only_signs_0_and_2(before: Record, command: &str) {
    let live: Vec<_> = iterate_signs()
        .map(|si| (si.index().base(), state(si)))
        .collect();
    assert_eq!(live, [(0, before), (2, before)], "{command}");
}

#[test]
#[expect(unsafe_code, reason = "lowers the live pool's limit and restores it")]
fn sign_test_mode_matches_original_without_mutations() {
    const COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        error,
        ..crate::test_tables::COMMAND_COSTS
    };
    const SHARED: crate::services::Services = crate::services::Services {
        ..crate::test_tables::SHARED
    };
    let services = Services {
        shared: &SHARED,
        costs: &COSTS,
    };
    let signs = TestSigns::new();
    let before = Record {
        kdtree_valid: true,
        ..placed(CompanyID::from_base(0))
    };
    for index in [0, 2] {
        add(&signs, index, before);
    }
    let assert_unchanged = |command| assert_only_signs_0_and_2(before, command);
    *ERROR.lock().unwrap() = None;
    let out = Cost(std::ptr::null_mut(), &COSTS);
    let test = DoCommandFlags::from_base(0);
    let mut actual = Vec::new();
    let placed = cmd_place_sign(
        &services,
        out,
        test,
        CmdPlaceSign {
            tile: TileIndex::from_base(3860),
            text: span("Alpha"),
        },
    );
    actual.push(("place-test".into(), result(Some(placed))));
    assert_unchanged("place-test");
    cmd_rename_sign(
        out,
        test,
        CmdRenameSign {
            sign_id: SignID::from_base(0),
            text: span("Beta"),
        },
    );
    actual.push(("rename-other-test".into(), result(None)));
    assert_unchanged("rename-other-test");
    cmd_move_sign(
        &services,
        out,
        test,
        CmdMoveSign {
            sign_id: SignID::from_base(2),
            tile: TileIndex::from_base(1022),
        },
    );
    actual.push(("move-other-test".into(), result(None)));
    assert_unchanged("move-other-test");
    cmd_rename_sign(
        out,
        test,
        CmdRenameSign {
            sign_id: SignID::from_base(2),
            text: span(""),
        },
    );
    actual.push(("delete-test".into(), result(None)));
    assert_unchanged("delete-test");
    let full_services = Services {
        // A full pool refuses with its own error, before a tile or a sign is read. All reads
        // and mutations except allocation/cost therefore use aborting defaults.
        shared: &crate::test_tables::SHARED,
        costs: &COSTS,
    };
    // SAFETY: The live pool, whose limit only this test's calls read until it is restored.
    let max_size = unsafe { &raw mut (*PoolCore::descriptor(SIGN_POOL.core())).max_size };
    // SAFETY: As above.
    let saved = unsafe { max_size.replace(SIGN_POOL.num_items()) };
    let placed = cmd_place_sign(
        &full_services,
        out,
        test,
        CmdPlaceSign {
            tile: TileIndex::from_base(3860),
            text: span("Full"),
        },
    );
    // SAFETY: As above.
    unsafe { max_size.write(saved) };
    actual.push(("place-full-test".into(), result(Some(placed))));
    assert_unchanged("place-full-test");
    let oracle = crate::oracle::parse(include_str!("test-mode-oracle.txt"));
    assert_eq!(crate::oracle::check(&oracle, "test-mode", actual), 5);
}

/// Helper: check `OWNER_DEITY` sign edit rules in `GM_NORMAL` vs `GM_EDITOR`.
fn assert_deity_sign_rules(services: &Services, out: Cost<'_>) {
    let place = |tile, text| {
        cmd_place_sign(
            services,
            out,
            execute(),
            CmdPlaceSign {
                tile,
                text: span(text),
            },
        )
    };
    let rename = |sign_id, text| {
        cmd_rename_sign(
            out,
            execute(),
            CmdRenameSign {
                sign_id,
                text: span(text),
            },
        );
    };
    let move_s =
        |sign_id, tile| cmd_move_sign(services, out, execute(), CmdMoveSign { sign_id, tile });

    crate::company_func::set_current_company(Owner::OWNER_DEITY);
    let deity_sign = place(TILE, "Deity");
    assert_eq!(
        (deity_sign, SignRef::get(deity_sign).owner()),
        (SignID::from_base(1), Owner::OWNER_DEITY)
    );
    assert!(ERROR.lock().unwrap().take().is_none());

    crate::company_func::set_current_company(COMPANY);
    assert!(!company_can_edit_sign(SignRef::get(deity_sign)));
    for act in ["No", ""] {
        rename(deity_sign, act);
        assert!(ERROR.lock().unwrap().take().is_some());
    }
    move_s(deity_sign, RAIL);
    assert!(ERROR.lock().unwrap().take().is_some());
    assert!(SignRef::get_if_valid(deity_sign).is_some());

    crate::company_func::set_current_company(Owner::OWNER_DEITY);
    assert!(company_can_edit_sign(SignRef::get(deity_sign)));
    rename(deity_sign, "Deity2");
    assert!(ERROR.lock().unwrap().take().is_none());

    crate::company_func::set_current_company(COMPANY);
    crate::session::set_game_mode(GameMode::GM_EDITOR);
    assert!(company_can_edit_sign(SignRef::get(deity_sign)));
    move_s(deity_sign, RAIL);
    assert!(ERROR.lock().unwrap().take().is_none());
    assert_eq!(SignRef::get(deity_sign).owner(), Owner::OWNER_DEITY);
    crate::session::set_game_mode(GameMode::GM_NORMAL);
}

/// Helper: check invalid IDs, double delete, lowest-free-slot reuse, and execute-mode pool-full refusal.
#[expect(
    unsafe_code,
    reason = "temporarily lowers and restores sign pool max_size"
)]
fn assert_sign_delete_reuse_and_full_pool(services: &Services, out: Cost<'_>, first: SignID) {
    let place = |text| {
        cmd_place_sign(
            services,
            out,
            execute(),
            CmdPlaceSign {
                tile: TILE,
                text: span(text),
            },
        )
    };
    let rename = |sign_id, text| {
        cmd_rename_sign(
            out,
            execute(),
            CmdRenameSign {
                sign_id,
                text: span(text),
            },
        );
    };

    rename(SignID::from_base(999), "X");
    assert!(ERROR.lock().unwrap().take().is_some());
    cmd_move_sign(
        services,
        out,
        execute(),
        CmdMoveSign {
            sign_id: SignID::from_base(999),
            tile: TILE,
        },
    );
    assert!(ERROR.lock().unwrap().take().is_some());
    rename(first, "");
    assert!(ERROR.lock().unwrap().take().is_none());
    assert!(SignRef::get_if_valid(first).is_none());
    rename(first, "");
    assert!(ERROR.lock().unwrap().take().is_some());

    assert_eq!(place("Reused"), SignID::from_base(0));
    assert!(ERROR.lock().unwrap().take().is_none());

    // SAFETY: Lowers and immediately restores the live sign pool limit.
    let max_size = unsafe { &raw mut (*PoolCore::descriptor(SIGN_POOL.core())).max_size };
    // SAFETY: As above.
    let saved_max = unsafe { max_size.replace(SIGN_POOL.num_items()) };
    let full = place("Full");
    // SAFETY: Restores the pool limit.
    unsafe { max_size.write(saved_max) };
    assert_eq!(full, SignID::Invalid);
    assert!(ERROR.lock().unwrap().take().is_some());
}

/// UTF-8 31-vs-32 character cap, `OWNER_DEITY` normal-vs-editor edit rules, invalid and
/// double-delete refusal, execute-mode pool-full refusal and lowest-free-slot reuse.
#[test]
#[expect(unsafe_code, reason = "reads live sign names")]
fn sign_boundaries_utf8_deity_invalid_delete_and_slot_reuse() {
    const REC_COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        error,
        ..crate::test_tables::COMMAND_COSTS
    };
    let saved_mode = crate::session::game_mode();
    install_map();
    let objects = crate::object_base::fixture::TestObjects::new();
    objects.add(|o| o.r#type = crate::object_type::ObjectType::OBJECT_OWNED_LAND);
    let _signs = TestSigns::new();
    let services = Services {
        shared: shared(),
        costs: &REC_COSTS,
    };
    let out = Cost(std::ptr::null_mut(), &REC_COSTS);
    crate::viewport::testing::bind();
    crate::gfx_func::testing::watch_screen_of(640, 480);
    crate::viewport::testing::open_viewport(10);
    crate::session::set_game_mode(GameMode::GM_NORMAL);
    crate::company_func::set_current_company(COMPANY);
    *ERROR.lock().unwrap() = None;

    let (ok_name, renamed_name, too_long) = ("é".repeat(31), "ü".repeat(31), "é".repeat(32));
    let place = |text: &str| {
        cmd_place_sign(
            &services,
            out,
            execute(),
            CmdPlaceSign {
                tile: TILE,
                text: span(text),
            },
        )
    };
    let rename = |sign_id, text: &str| {
        cmd_rename_sign(
            out,
            execute(),
            CmdRenameSign {
                sign_id,
                text: span(text),
            },
        );
    };

    assert_eq!(place(&too_long), SignID::Invalid);
    assert!(ERROR.lock().unwrap().take().is_some());
    assert_eq!(SIGN_POOL.num_items(), 0);

    let first = place(&ok_name);
    assert_eq!(first, SignID::from_base(0));
    assert!(ERROR.lock().unwrap().take().is_none());
    // SAFETY: The live sign's name, read before any mutation.
    let initial = unsafe { SignRef::get(first).name().bytes() };
    assert_eq!(initial, ok_name.as_bytes());

    rename(first, &too_long);
    assert!(ERROR.lock().unwrap().take().is_some());
    // SAFETY: As above.
    let unchanged = unsafe { SignRef::get(first).name().bytes() };
    assert_eq!(unchanged, ok_name.as_bytes());

    rename(first, &renamed_name);
    assert!(ERROR.lock().unwrap().take().is_none());
    // SAFETY: As above.
    let updated = unsafe { SignRef::get(first).name().bytes() };
    assert_eq!(updated, renamed_name.as_bytes());

    assert_deity_sign_rules(&services, out);
    assert_sign_delete_reuse_and_full_pool(&services, out, first);
    crate::session::set_game_mode(saved_mode);
}
