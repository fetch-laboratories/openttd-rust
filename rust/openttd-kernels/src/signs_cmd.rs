/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sign commands of `signs_cmd.cpp` and `CompanyCanEditSign` of `signs.cpp`.
//!
//! Signs, their names and the viewport sign index stay native. [`Services`] reaches each
//! member a body reads or writes through a leaf that returns the member's address, and each
//! native operation through a leaf of its own. Contract: a command runs with the game-state
//! mutex held; a sign's address is live from the lookup or allocation that returns it until
//! `delete_sign`, and no address is used after that deletion. Rust loads and stores through an
//! address at the original's point and holds no reference across a call.
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::PoolCursor;
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::openttd::GameMode;
use crate::script_object::PackCommand;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, Cost, Services as Shared};
use crate::signs_type::{MAX_LENGTH_SIGN_NAME_CHARS, Sign, SignID};
use crate::table::strings::STR_ERROR_TOO_MANY_SIGNS;
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::service_table! {
    fn abi_service_table;
    /// The native operations and `Sign` members the sign commands use.
    "OpenTTDSignServices" ["signs"] => pub struct Services {
        /// `Sign::CanAllocateItem()`.
        pub can_allocate: extern "C" fn() -> bool,
        /// The command cost table.
        pub costs: &'static CommandCostServices = &crate::test_tables::COMMAND_COSTS,
        /// `delete si`.
        pub delete_sign: extern "C" fn(*mut Sign),
        /// `_viewport_sign_kdtree.Remove(ViewportSignKdtreeItem::MakeSign(index))`.
        pub kdtree_remove: extern "C" fn(SignID),
        /// `&si->sign.kdtree_valid`.
        pub kdtree_valid: extern "C" fn(*mut Sign) -> *mut bool,
        /// `si->sign.MarkDirty()`.
        pub mark_dirty: extern "C" fn(*mut Sign),
        /// `new Sign(owner, x, y, z, text)`: the sign and its index.
        pub new_sign: extern "C" fn(Owner, i32, i32, i32, ByteSpan) -> PoolCursor,
        /// `&si->owner`, of a sign that may be `const`; a writer derives write access from it only
        /// where it holds a mutable sign.
        pub owner: extern "C" fn(*const Sign) -> *const Owner,
        /// `si->name = text`.
        pub set_name: extern "C" fn(*mut Sign, ByteSpan),
        /// The shared table.
        pub shared: &'static Shared = &crate::test_tables::SHARED,
        /// `Sign::GetIfValid(index)`.
        pub sign: extern "C" fn(SignID) -> *mut Sign,
        /// `si->UpdateVirtCoord()`.
        pub update_virt_coord: extern "C" fn(*mut Sign),
        /// `&si->x`.
        pub x: extern "C" fn(*mut Sign) -> *mut i32,
        /// `&si->y`.
        pub y: extern "C" fn(*mut Sign) -> *mut i32,
        /// `&si->z`.
        pub z: extern "C" fn(*mut Sign) -> *mut i32,
    }
}

/// The value at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized load of a live native member")]
pub(crate) fn load<T: Copy>(member: *const T) -> T {
    // SAFETY: The module contract: the leaf returned the address of a live sign's member.
    unsafe { member.read() }
}

/// Store `value` at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized store to a live native member")]
fn store<T>(member: *mut T, value: T) {
    // SAFETY: The module contract: the leaf returned the address of a live sign's member.
    unsafe { member.write(value) }
}

/// `_current_company`.
fn current_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.shared.current_company)())
}

/// `Utf8StringLength(text)`.
pub(crate) fn utf8_string_length(s: &Services, text: ByteSpan) -> usize {
    (s.shared.utf8_length)(text.data, text.size)
}

/// `TileX(tile) * TILE_SIZE` and `TileY(tile) * TILE_SIZE`, as the `int` the commands store.
fn tile_pixel_xy(s: &Services, tile: TileIndex) -> (i32, i32) {
    let map = s.shared.map();
    let x = map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed();
    let y = map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed();
    (x, y)
}

/// `CompanyCanEditSign` (`signs.cpp`): check if the current company can rename or move a given
/// sign.
pub(crate) fn company_can_edit_sign(s: &Services, si: *const Sign) -> bool {
    if load((s.owner)(si)) == Owner::OWNER_DEITY
        && current_company(s) != Owner::OWNER_DEITY
        && crate::session::game_mode() != GameMode::GM_EDITOR
    {
        return false;
    }
    true
}

/// Arguments of `CmdPlaceSign`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdPlaceSign<T = ByteSpan> {
    /// tile to place sign at
    pub tile: TileIndex,
    /// contents of the sign
    pub text: T,
}

impl PackCommand for CmdPlaceSign<&[u8]> {
    const PACKED_SIZE: usize = 5;
    const HAS_STRINGS: bool = true;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base()).write_string(self.text);
    }
}

/// `CmdPlaceSign`: place a sign at the given coordinates. Ownership of sign has no effect
/// whatsoever except for the colour the sign gets for easy recognition, but everybody is able
/// to rename/remove it. `out` starts as `CommandCost()`; only errors are written. Returns the
/// ID of the new sign.
#[allow(
    clippy::cast_possible_truncation,
    reason = "`si->index` is the sign's `SignID`, a `uint16_t` pool index"
)]
pub(crate) fn cmd_place_sign(
    s: &Services,
    out: Cost<'_>,
    flags: DoCommandFlags,
    cmd: CmdPlaceSign,
) -> SignID {
    let CmdPlaceSign { tile, text } = cmd;
    /* Try to locate a new sign */
    if !(s.can_allocate)() {
        out.error(STR_ERROR_TOO_MANY_SIGNS);
        return SignID::Invalid;
    }

    /* Check sign text length if any */
    if utf8_string_length(s, text) >= MAX_LENGTH_SIGN_NAME_CHARS {
        crate::command_func::cmd_error(out);
        return SignID::Invalid;
    }

    /* When we execute, really make the sign */
    if flags.test(DoCommandFlag::Execute) {
        let (x, y) = tile_pixel_xy(s, tile);

        let owner = if crate::session::game_mode() == GameMode::GM_EDITOR {
            Owner::OWNER_DEITY
        } else {
            current_company(s)
        };
        let z = crate::movement::get_slope_pixel_z(s.shared, x, y, false);
        let si = (s.new_sign)(owner, x, y, z, text);

        (s.update_virt_coord)(si.item.cast());
        invalidate_window_data(
            WindowClass::WC_SIGN_LIST,
            WindowNumber::from_base(0),
            0,
            false,
        );
        return SignID::from_base(si.index as u16);
    }

    SignID::Invalid
}

/// Arguments of `CmdRenameSign`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRenameSign<T = ByteSpan> {
    /// index of the sign to be renamed/removed
    pub sign_id: SignID,
    /// the new name or an empty string when resetting to the default
    pub text: T,
}

impl PackCommand for CmdRenameSign<&[u8]> {
    const PACKED_SIZE: usize = 3;
    const HAS_STRINGS: bool = true;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u16(self.sign_id.base()).write_string(self.text);
    }
}

/// `CmdRenameSign`: rename a sign. If the new name of the sign is empty, we assume the user
/// wanted to delete it. So delete it. Ownership of signs has no meaning/effect whatsoever
/// except for eyecandy. `out` starts as `CommandCost()`; only errors are written.
pub(crate) fn cmd_rename_sign(
    s: &Services,
    out: Cost<'_>,
    flags: DoCommandFlags,
    cmd: CmdRenameSign,
) {
    let CmdRenameSign { sign_id, text } = cmd;
    let si = (s.sign)(sign_id);
    if si.is_null() {
        return crate::command_func::cmd_error(out);
    }
    if !company_can_edit_sign(s, si) {
        return crate::command_func::cmd_error(out);
    }

    /* Rename the sign when the text is not empty, otherwise remove it */
    if text.size != 0 {
        if utf8_string_length(s, text) >= MAX_LENGTH_SIGN_NAME_CHARS {
            return crate::command_func::cmd_error(out);
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Assign the new one */
            (s.set_name)(si, text);
            if crate::session::game_mode() != GameMode::GM_EDITOR {
                store((s.owner)(si).cast_mut(), current_company(s));
            }

            (s.update_virt_coord)(si);
            invalidate_window_data(
                WindowClass::WC_SIGN_LIST,
                WindowNumber::from_base(0),
                1,
                false,
            );
        }
    } else {
        // Delete sign
        if flags.test(DoCommandFlag::Execute) {
            (s.mark_dirty)(si);
            if load((s.kdtree_valid)(si)) {
                (s.kdtree_remove)(sign_id);
            }
            (s.delete_sign)(si);

            invalidate_window_data(
                WindowClass::WC_SIGN_LIST,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }
    }
}

/// Arguments of `CmdMoveSign`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdMoveSign {
    /// index of the sign to be moved
    pub sign_id: SignID,
    /// tile to place the sign at
    pub tile: TileIndex,
}

/// `CmdMoveSign`: move a sign to the given coordinates. Ownership of signs has no
/// meaning/effect whatsoever except for eyecandy. `out` starts as `CommandCost()`; only errors
/// are written.
pub(crate) fn cmd_move_sign(s: &Services, out: Cost<'_>, flags: DoCommandFlags, cmd: CmdMoveSign) {
    let CmdMoveSign { sign_id, tile } = cmd;
    let si = (s.sign)(sign_id);
    if si.is_null() {
        return crate::command_func::cmd_error(out);
    }
    if !company_can_edit_sign(s, si) {
        return crate::command_func::cmd_error(out);
    }

    /* Move the sign */
    if flags.test(DoCommandFlag::Execute) {
        let (x, y) = tile_pixel_xy(s, tile);

        store((s.x)(si), x);
        store((s.y)(si), y);
        let z = crate::movement::get_slope_pixel_z(s.shared, x, y, false);
        store((s.z)(si), z);
        if crate::session::game_mode() != GameMode::GM_EDITOR {
            store((s.owner)(si).cast_mut(), current_company(s));
        }

        (s.update_virt_coord)(si);
    }
}

/// `CmdPlaceSign`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_sign_place(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    tile: TileIndex,
    text: ByteSpan,
) -> SignID {
    let cmd = CmdPlaceSign { tile, text };
    cmd_place_sign(s, Cost(out, s.costs), DoCommandFlags::from_base(flags), cmd)
}

/// `CmdRenameSign`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_sign_rename(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    sign_id: SignID,
    text: ByteSpan,
) {
    let cmd = CmdRenameSign { sign_id, text };
    cmd_rename_sign(s, Cost(out, s.costs), DoCommandFlags::from_base(flags), cmd);
}

/// `CmdMoveSign`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_sign_move(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    sign_id: SignID,
    tile: TileIndex,
) {
    let cmd = CmdMoveSign { sign_id, tile };
    cmd_move_sign(s, Cost(out, s.costs), DoCommandFlags::from_base(flags), cmd);
}

/// `CompanyCanEditSign(si)`, for the native callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_company_can_edit_sign_abi(s: &Services, si: *const Sign) -> u8 {
    u8::from(company_can_edit_sign(s, si))
}

#[cfg(test)]
mod evidence_tests;
