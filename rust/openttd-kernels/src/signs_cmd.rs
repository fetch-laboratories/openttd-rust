/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sign commands of `signs_cmd.cpp` and `CompanyCanEditSign` of `signs.cpp`.
//!
//! Contract: a command runs with the game-state mutex held. The signs are the pool's records
//! (`signs_base.rs`), each member loaded or stored in place at the original's point; the
//! viewport and window operations over a sign stay native leaves.
use crate::command::PostedCommand;
use crate::command_type::{Commands, DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::industrytype::NativeVec;
use crate::openttd::GameMode;
use crate::script_object::PackCommand;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, Cost, Services as Shared};
use crate::signs_base::{SIGN_POOL, Sign, SignRef};
use crate::signs_type::{MAX_LENGTH_SIGN_NAME_CHARS, SignID};
use crate::table::strings::STR_ERROR_TOO_MANY_SIGNS;
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::service_table! {
    fn abi_service_table;
    /// The native operations the sign commands use.
    "OpenTTDSignServices" ["signs"] => pub struct Services {
        /// The command cost table.
        pub costs: &'static CommandCostServices = &crate::test_tables::COMMAND_COSTS,
        /// `DeleteRenameSignWindow(sign)`.
        pub delete_rename_sign_window: extern "C" fn(SignID),
        /// `_viewport_sign_kdtree.Remove(ViewportSignKdtreeItem::MakeSign(index))`.
        pub kdtree_remove: extern "C" fn(SignID),
        /// `si->sign.MarkDirty()`.
        pub mark_dirty: extern "C" fn(*mut Sign),
        /// The shared table.
        pub shared: &'static Shared = &crate::test_tables::SHARED,
        /// `Sign::UpdateVirtCoord()`.
        pub update_virt_coord: extern "C" fn(*mut Sign),
    }
}

/// `_current_company`.
fn current_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.shared.current_company)())
}

/// `Utf8StringLength(text)`.
pub(crate) fn utf8_string_length(shared: &Shared, text: ByteSpan) -> usize {
    (shared.utf8_length)(text.data, text.size)
}

/// `TileX(tile) * TILE_SIZE` and `TileY(tile) * TILE_SIZE`, as the `int` the commands store.
fn tile_pixel_xy(s: &Services, tile: TileIndex) -> (i32, i32) {
    let map = s.shared.map();
    let x = map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed();
    let y = map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed();
    (x, y)
}

/// `std::string{name}` of the text a command lends.
#[expect(unsafe_code, reason = "copies the command's borrowed text")]
fn owned_name(name: ByteSpan) -> NativeVec<u8> {
    // SAFETY: The command's text is readable for the call.
    unsafe { crate::owned_bytes::copy(name) }
}

/// `CompanyCanEditSign` (`signs.cpp`): check if the current company can rename or move a given
/// sign.
pub(crate) fn company_can_edit_sign(s: &Services, si: SignRef) -> bool {
    if si.owner() == Owner::OWNER_DEITY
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

/// `Command<CMD_PLACE_SIGN>::Post`.
impl PostedCommand for CmdPlaceSign<&[u8]> {
    type Context = Services;
    const CMD: Commands = Commands::CMD_PLACE_SIGN;
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        let (tile, text) = (self.tile, ByteSpan::of(self.text));
        cmd_place_sign(context, out, flags, CmdPlaceSign { tile, text });
    }
    fn tile(&self) -> TileIndex {
        self.tile
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| PackCommand::pack(self, w))
    }
}

/// `CmdPlaceSign`: place a sign at the given coordinates. Ownership of sign has no effect
/// whatsoever except for the colour the sign gets for easy recognition, but everybody is able
/// to rename/remove it. `out` starts as `CommandCost()`; only errors are written. Returns the
/// ID of the new sign.
pub(crate) fn cmd_place_sign(
    s: &Services,
    out: Cost<'_>,
    flags: DoCommandFlags,
    cmd: CmdPlaceSign,
) -> SignID {
    let CmdPlaceSign { tile, text } = cmd;
    /* Try to locate a new sign */
    if !SIGN_POOL.can_allocate(1) {
        out.error(STR_ERROR_TOO_MANY_SIGNS);
        return SignID::Invalid;
    }

    /* Check sign text length if any */
    if utf8_string_length(s.shared, text) >= MAX_LENGTH_SIGN_NAME_CHARS {
        crate::command_func::cmd_error(out);
        return SignID::Invalid;
    }

    /* When we execute, really make the sign */
    if flags.test(DoCommandFlag::Execute) {
        let (x, y) = tile_pixel_xy(s, tile);

        // The pool takes the slot before the constructor's arguments are evaluated.
        let si = SignRef(SIGN_POOL.allocate(s.shared, |index| {
            let owner = if crate::session::game_mode() == GameMode::GM_EDITOR {
                Owner::OWNER_DEITY
            } else {
                current_company(s)
            };
            let z = crate::movement::get_slope_pixel_z(s.shared, x, y, false);
            Sign {
                name: owned_name(text),
                x,
                y,
                z,
                owner,
                ..Sign::new(index)
            }
        }));

        (s.update_virt_coord)(si.0);
        invalidate_window_data(
            WindowClass::WC_SIGN_LIST,
            WindowNumber::from_base(0),
            0,
            false,
        );
        return si.index();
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
    let Some(si) = SignRef::get_if_valid(sign_id) else {
        return crate::command_func::cmd_error(out);
    };
    if !company_can_edit_sign(s, si) {
        return crate::command_func::cmd_error(out);
    }

    /* Rename the sign when the text is not empty, otherwise remove it */
    if text.size != 0 {
        if utf8_string_length(s.shared, text) >= MAX_LENGTH_SIGN_NAME_CHARS {
            return crate::command_func::cmd_error(out);
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Assign the new one */
            si.set_name(text);
            if crate::session::game_mode() != GameMode::GM_EDITOR {
                si.set_owner(current_company(s));
            }

            (s.update_virt_coord)(si.0);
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
            (s.mark_dirty)(si.0);
            if si.kdtree_valid() {
                (s.kdtree_remove)(sign_id);
            }
            si.delete(s);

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
    let Some(si) = SignRef::get_if_valid(sign_id) else {
        return crate::command_func::cmd_error(out);
    };
    if !company_can_edit_sign(s, si) {
        return crate::command_func::cmd_error(out);
    }

    /* Move the sign */
    if flags.test(DoCommandFlag::Execute) {
        let (x, y) = tile_pixel_xy(s, tile);

        si.set_x(x);
        si.set_y(y);
        let z = crate::movement::get_slope_pixel_z(s.shared, x, y, false);
        si.set_z(z);
        if crate::session::game_mode() != GameMode::GM_EDITOR {
            si.set_owner(current_company(s));
        }

        (s.update_virt_coord)(si.0);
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
    u8::from(company_can_edit_sign(s, SignRef(si.cast_mut())))
}

#[cfg(test)]
mod evidence_tests;
