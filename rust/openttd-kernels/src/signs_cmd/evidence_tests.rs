/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Sign command evidence, separate from the production map callers.

use super::{
    CmdMoveSign, CmdPlaceSign, CmdRenameSign, Services, cmd_move_sign, cmd_place_sign,
    cmd_rename_sign, company_can_edit_sign,
};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::PoolCursor;
use crate::company_type::{CompanyID, Owner};
use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
use crate::openttd::GameMode;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::signs_type::{Sign, SignID};
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::window_func::testing::Effect;
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::sync::Mutex;

/// The members of a stand-in sign the leaves below reach, in place of the native `Sign`.
#[repr(C)]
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
    /// The first bytes of `name`.
    name: [u8; 4],
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The one stand-in sign of this thread.
    static RECORD: Cell<Record> = const {
        Cell::new(Record {
            owner: CompanyID::from_base(0),
            x: 0,
            y: 0,
            z: 0,
            kdtree_valid: false,
            name: [0; 4],
        })
    };
    /// Each leaf call, with the stand-in's state when it was made.
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

/// One leaf or window call a command made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    /// The `owner` member leaf: a read or a write of `si->owner`.
    OwnerAccess,
    /// `GetSlopePixelZ`'s `IsObjectType(tile, OBJECT_OWNED_LAND)` on the object tile, with
    /// the stand-in's state while the height is being calculated.
    Height(Record),
    NewSign(Owner, i32, i32, i32),
    SetName(Record),
    UpdateVirtCoord(Record),
    MarkDirty(Record),
    KdtreeRemove(SignID),
    DeleteSign,
    Window(Effect),
}

/// The bytes of a command's borrowed text, copied.
#[allow(
    unsafe_code,
    reason = "the test reads the text the command under test lends its leaf"
)]
fn text_bytes(text: ByteSpan) -> Vec<u8> {
    // SAFETY: The command's borrowed text, live for the leaf call.
    unsafe { text.bytes() }.to_vec()
}
/// The first four bytes of a name, zero-padded.
fn name_prefix(text: ByteSpan) -> [u8; 4] {
    let bytes = text_bytes(text);
    let mut name = [0; 4];
    name[..bytes.len().min(4)].copy_from_slice(&bytes[..bytes.len().min(4)]);
    name
}

fn record(call: Call) {
    CALLS.with(|c| c.borrow_mut().push(call));
}
fn state() -> Record {
    RECORD.get()
}
fn sign_address() -> *mut Sign {
    RECORD.with(Cell::as_ptr).cast()
}
/// The address of the member at `offset` of the stand-in `si` names.
fn member<T>(si: *mut Sign, offset: usize) -> *mut T {
    assert_eq!(si, sign_address());
    si.cast::<u8>().wrapping_add(offset).cast()
}

extern "C" fn sign(id: SignID) -> *mut Sign {
    if id == SignID::from_base(7) {
        sign_address()
    } else {
        std::ptr::null_mut()
    }
}
extern "C" fn can_allocate() -> bool {
    true
}
extern "C" fn new_sign(owner: Owner, x: i32, y: i32, z: i32, text: ByteSpan) -> PoolCursor {
    record(Call::NewSign(owner, x, y, z));
    let name = name_prefix(text);
    RECORD.set(Record {
        owner,
        x,
        y,
        z,
        kdtree_valid: false,
        name,
    });
    PoolCursor {
        item: sign_address().cast(),
        index: 7,
    }
}
extern "C" fn delete_sign(si: *mut Sign) {
    assert_eq!(si, sign_address());
    record(Call::DeleteSign);
}
extern "C" fn update_virt_coord(si: *mut Sign) {
    assert_eq!(si, sign_address());
    record(Call::UpdateVirtCoord(state()));
}
extern "C" fn mark_dirty(si: *mut Sign) {
    assert_eq!(si, sign_address());
    record(Call::MarkDirty(state()));
}
extern "C" fn kdtree_valid(si: *mut Sign) -> *mut bool {
    member(si, std::mem::offset_of!(Record, kdtree_valid))
}
extern "C" fn kdtree_remove(index: SignID) {
    record(Call::KdtreeRemove(index));
}
extern "C" fn set_name(si: *mut Sign, text: ByteSpan) {
    assert_eq!(si, sign_address());
    RECORD.set(Record {
        name: name_prefix(text),
        ..state()
    });
    record(Call::SetName(state()));
}
extern "C" fn owner(si: *const Sign) -> *const Owner {
    record(Call::OwnerAccess);
    member::<Owner>(si.cast_mut(), std::mem::offset_of!(Record, owner)).cast_const()
}
extern "C" fn x(si: *mut Sign) -> *mut i32 {
    member(si, std::mem::offset_of!(Record, x))
}
extern "C" fn y(si: *mut Sign) -> *mut i32 {
    member(si, std::mem::offset_of!(Record, y))
}
extern "C" fn z(si: *mut Sign) -> *mut i32 {
    member(si, std::mem::offset_of!(Record, z))
}
extern "C" fn company_three() -> u8 {
    3
}
extern "C" fn utf8_length(data: *const u8, size: usize) -> usize {
    text_bytes(ByteSpan { data, size }).len()
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    unreachable!()
}
extern "C" fn native_assert(ok: bool) {
    assert!(ok);
}
extern "C" fn no_error(_: *mut CommandCost, _: u32) {
    unreachable!("the commands succeed")
}

/// `IsObjectType(tile, OBJECT_OWNED_LAND)`, which `GetSlopePixelZ` asks of the object tile:
/// owned land, whose height is its slope's.
extern "C" fn owned_land(tile: u32) -> bool {
    assert_eq!(tile, TILE.base());
    record(Call::Height(state()));
    true
}
const RAIL_GROUND: crate::ground::RailServices = crate::ground::RailServices {
    tracks: crate::test_tables::unreachable1,
    ground: crate::test_tables::unreachable1,
    set_ground: crate::test_tables::unreachable2,
    owned_land,
};
const RAIL_MAP: crate::services::RailMapServices = crate::services::RailMapServices {
    ground: &RAIL_GROUND,
    ..crate::test_tables::RAIL_MAP
};
const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
    rail_map: &RAIL_MAP,
    ..crate::test_tables::COMMANDS
};
const STATION_COMMANDS: crate::station_cmd::CommandServicesTable =
    crate::station_cmd::CommandServicesTable {
        command: &COMMANDS,
        ..crate::test_tables::STATION_COMMANDS
    };
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    &STATION_COMMANDS
}

/// A shared table whose movement table reaches it back, over the map `install_map`
/// installs, with `_current_company` 3 and a byte-counting `Utf8StringLength`.
#[allow(
    unsafe_code,
    reason = "the test closes the cycle between its leaked shared and movement tables"
)]
fn shared() -> &'static crate::services::Services {
    let shared = Box::into_raw(Box::new(crate::services::Services {
        current_company: company_three,
        utf8_length,
        station_commands,
        ..crate::services::fixture(std::ptr::null_mut(), random)
    }));
    let movement = Box::leak(Box::new(crate::movement::MovementServices {
        shared: shared.cast_const(),
        native_assert,
        ..crate::test_tables::MOVEMENT
    }));
    // SAFETY: The leaked table, written once before its only reference is formed.
    unsafe {
        (*shared).movement = &raw const *movement;
        &*shared
    }
}

/// A flat 4 by 4 map at height 2, so `GetSlopePixelZ` is 16 everywhere: clear tiles and, at
/// [`TILE`], an object, whose height calculation asks the `owned_land` leaf.
fn install_map() -> (Vec<BaseTileLayout>, Vec<ExtendedTileLayout>) {
    use crate::tile_type::TileType;
    let base: Vec<_> = (0..16_u32)
        .map(|index| BaseTileLayout {
            kind: if index == TILE.base() {
                TileType::MP_OBJECT.to_underlying() << 4
            } else {
                TileType::MP_CLEAR.to_underlying() << 4
            },
            height: 2,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let extended: Vec<_> = (0..16)
        .map(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    crate::map_func::fixture::set(
        TileTypeAllocation {
            base: base.as_ptr(),
            extended: extended.as_ptr(),
            count: 16,
            assertions: true,
        },
        2,
    );
    (base, extended)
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
/// `_current_company`.
const COMPANY: CompanyID = CompanyID::from_base(3);
/// The owner of the sign a rename or move edits.
const OTHER: CompanyID = CompanyID::from_base(5);

/// The sign table of the leaves above.
fn recording_services() -> Services {
    Services {
        shared: shared(),
        costs: &COSTS,
        sign,
        can_allocate,
        new_sign,
        delete_sign,
        update_virt_coord,
        mark_dirty,
        kdtree_valid,
        kdtree_remove,
        set_name,
        owner,
        x,
        y,
        z,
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
/// `InvalidateWindowData(WC_SIGN_LIST, 0, data)`.
fn sign_list(data: i32) -> Call {
    Call::Window(Effect::InvalidateWindowData(
        WindowClass::WC_SIGN_LIST,
        WindowNumber::from_base(0),
        data,
        false,
    ))
}
/// The stand-in after a placement on [`TILE`].
fn placed(owner: Owner) -> Record {
    Record {
        owner,
        x: 16,
        y: 16,
        z: 16,
        kdtree_valid: false,
        name: *b"Alph",
    }
}

/// `CmdPlaceSign`: the height is calculated, the sign is made with the deity as owner in the
/// editor, else the current company, then `UpdateVirtCoord`, then the sign list is
/// invalidated with data 0.
fn check_place(s: &Services, editor: bool) {
    let actor = if editor { Owner::DEITY } else { COMPANY };
    let before = placed(OTHER);
    RECORD.set(before);
    let cmd = CmdPlaceSign {
        tile: TILE,
        text: text("Alpha"),
    };
    assert_eq!(
        cmd_place_sign(s, out(), execute(), cmd),
        SignID::from_base(7)
    );
    assert_eq!(
        take(),
        [
            Call::Height(before),
            Call::NewSign(actor, 16, 16, 16),
            Call::UpdateVirtCoord(placed(actor)),
            sign_list(0),
        ],
        "place, editor {editor}"
    );
}

/// `CmdRenameSign` with a name: `CompanyCanEditSign`'s owner read, the name, then the owner
/// store outside the editor only (the editor accesses the member for nothing else), then
/// `UpdateVirtCoord`, then the sign list is invalidated with data 1.
fn check_rename(s: &Services, editor: bool) {
    RECORD.set(placed(OTHER));
    let cmd = CmdRenameSign {
        sign_id: SignID::from_base(7),
        text: text("Beta"),
    };
    cmd_rename_sign(s, out(), execute(), cmd);
    let renamed = Record {
        name: *b"Beta",
        ..placed(OTHER)
    };
    let mut expected = vec![Call::OwnerAccess, Call::SetName(renamed)];
    let owner = if editor {
        OTHER
    } else {
        expected.push(Call::OwnerAccess);
        COMPANY
    };
    expected.extend([
        Call::UpdateVirtCoord(Record { owner, ..renamed }),
        sign_list(1),
    ]);
    assert_eq!(take(), expected, "rename, editor {editor}");
}

/// `CmdRenameSign` with an empty name: `CompanyCanEditSign`'s owner read, `MarkDirty`, the viewport index removal only while
/// `kdtree_valid` is set, the deletion, then the sign list is invalidated with data 0.
fn check_delete(s: &Services, editor: bool) {
    for valid in [true, false] {
        RECORD.set(Record {
            kdtree_valid: valid,
            ..placed(OTHER)
        });
        let cmd = CmdRenameSign {
            sign_id: SignID::from_base(7),
            text: text(""),
        };
        cmd_rename_sign(s, out(), execute(), cmd);
        let mut expected = vec![
            Call::OwnerAccess,
            Call::MarkDirty(Record {
                kdtree_valid: valid,
                ..placed(OTHER)
            }),
        ];
        if valid {
            expected.push(Call::KdtreeRemove(SignID::from_base(7)));
        }
        expected.extend([Call::DeleteSign, sign_list(0)]);
        assert_eq!(take(), expected, "delete, kdtree {valid}, editor {editor}");
    }
}

/// `CmdMoveSign`: `CompanyCanEditSign`'s owner read; `x` and `y` are stored before the height
/// is calculated; then `z`, and the owner outside the editor only, are stored before
/// `UpdateVirtCoord`; no window is invalidated.
fn check_move(s: &Services, editor: bool) {
    let before = Record {
        owner: OTHER,
        x: 99,
        y: 99,
        z: 99,
        kdtree_valid: false,
        name: *b"Beta",
    };
    RECORD.set(before);
    let cmd = CmdMoveSign {
        sign_id: SignID::from_base(7),
        tile: TILE,
    };
    cmd_move_sign(s, out(), execute(), cmd);
    let mut expected = vec![
        Call::OwnerAccess,
        Call::Height(Record {
            x: 16,
            y: 16,
            ..before
        }),
    ];
    let owner = if editor {
        OTHER
    } else {
        expected.push(Call::OwnerAccess);
        COMPANY
    };
    expected.push(Call::UpdateVirtCoord(Record {
        owner,
        x: 16,
        y: 16,
        z: 16,
        ..before
    }));
    assert_eq!(take(), expected, "move, editor {editor}");
}

#[test]
fn sign_commands_make_the_original_calls_in_order() {
    // Sequences written out from `signs_cmd.cpp`: `CmdPlaceSign`, `CmdRenameSign` with a
    // name and with an empty one, and `CmdMoveSign`, in a game and in the editor.
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let saved_mode = crate::session::game_mode();
    let _map = install_map();
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(|effect| record(Call::Window(*effect))));
    let s = recording_services();
    for editor in [false, true] {
        crate::session::set_game_mode(if editor {
            GameMode::GM_EDITOR
        } else {
            GameMode::GM_NORMAL
        });
        check_place(&s, editor);
        check_rename(&s, editor);
        check_delete(&s, editor);
        check_move(&s, editor);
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
    let services = Services {
        owner,
        ..crate::test_tables::SIGN_COMMANDS
    };
    RECORD.set(Record {
        owner: CompanyID::from_base(0),
        ..state()
    });
    // The owner leaf supplies the sole read, from the stand-in record.
    // All other services abort on use, including the current-company callback.
    assert!(company_can_edit_sign(&services, sign_address()));
}

static ERROR: Mutex<Option<u32>> = Mutex::new(None);
extern "C" fn error(_: *mut CommandCost, message: u32) {
    *ERROR.lock().unwrap() = Some(message);
}
extern "C" fn full() -> bool {
    false
}
extern "C" fn ascii_length(data: *const u8, size: usize) -> usize {
    // These transferred inputs are exactly the original ASCII Alpha and Beta.
    // Actual multibyte 31/32-character limits stay on the native UTF-8 route.
    let text = text_bytes(ByteSpan { data, size });
    assert!(matches!(text.as_slice(), b"Alpha" | b"Beta"));
    text.len()
}
extern "C" fn sign_or_other(id: SignID) -> *mut Sign {
    assert!(matches!(id.base(), 0 | 2));
    // Only the owner leaf receives this address, which names the stand-in record.
    sign_address()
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

#[test]
fn sign_test_mode_matches_original_without_mutations() {
    const COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        error,
        ..crate::test_tables::COMMAND_COSTS
    };
    const SHARED: crate::services::Services = crate::services::Services {
        utf8_length: ascii_length,
        ..crate::test_tables::SHARED
    };
    let services = Services {
        shared: &SHARED,
        costs: &COSTS,
        sign: sign_or_other,
        owner,
        can_allocate,
        ..crate::test_tables::SIGN_COMMANDS
    };
    RECORD.set(Record {
        owner: CompanyID::from_base(0),
        ..state()
    });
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
    cmd_rename_sign(
        &services,
        out,
        test,
        CmdRenameSign {
            sign_id: SignID::from_base(0),
            text: span("Beta"),
        },
    );
    actual.push(("rename-other-test".into(), result(None)));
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
    cmd_rename_sign(
        &services,
        out,
        test,
        CmdRenameSign {
            sign_id: SignID::from_base(2),
            text: span(""),
        },
    );
    actual.push(("delete-test".into(), result(None)));
    let full_services = Services {
        // Exhaustion must refuse before even the native length read. All reads
        // and mutations except allocation/cost therefore use aborting defaults.
        shared: &crate::test_tables::SHARED,
        costs: &COSTS,
        can_allocate: full,
        ..crate::test_tables::SIGN_COMMANDS
    };
    let placed = cmd_place_sign(
        &full_services,
        out,
        test,
        CmdPlaceSign {
            tile: TileIndex::from_base(3860),
            text: span("Full"),
        },
    );
    actual.push(("place-full-test".into(), result(Some(placed))));
    let oracle = crate::oracle::parse(include_str!("test-mode-oracle.txt"));
    assert_eq!(crate::oracle::check(&oracle, "test-mode", actual), 5);
}
