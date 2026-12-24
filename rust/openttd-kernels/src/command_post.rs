/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The commands Rust posts: `Command<cmd>::Post` of `CMD_PAUSE`, `CMD_SET_COMPANY_COLOUR`,
//! `CMD_COMPANY_CTRL` and `CMD_CLEAR_ORDER_BACKUP`, each an argument struct posted through
//! [`crate::command::internal_post`], the one `SendNet`, of `CMD_SET_COMPANY_MANAGER_FACE`,
//! and the table of the posts.
//!
//! The tables live for the process; each procedure is synchronous, and no borrow of company or
//! world state crosses a native call or a procedure that can delete a company.
use crate::command::PostedCommand;
use crate::command_func::cmd_error;
use crate::command_type::{Commands, DoCommandFlags};
use crate::company::CmdCompanyCtrl;
use crate::company_identity::CmdSetCompanyColour;
use crate::company_type::{CompanyCtrlAction, CompanyID, CompanyManagerFace, CompanyRemoveReason};
use crate::endian_buffer::EndianBufferWriter;
use crate::gfx_type::Colours;
use crate::network_type::ClientID;
use crate::openttd::PauseMode;
use crate::orders::CmdClearOrderBackup;
use crate::services::{ByteSpan, CommandServices, Cost};
use crate::session::CmdPause;
use crate::table::strings::STR_NULL;
use crate::tile_type::TileIndex;

/// The tables the posts read.
#[repr(C)]
pub struct Services {
    /// The command table.
    pub(crate) command: extern "C" fn() -> &'static CommandServices,
    /// The network command table, for `NetworkSendCommand`.
    pub(crate) network: extern "C" fn() -> &'static crate::network_command::Services,
    /// The session table, for `CmdPause`.
    pub(crate) session: extern "C" fn() -> &'static crate::session::Services,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDCommandPostServices" ["probe"] => Services {
        command,
        network,
        session,
    };
}

/// `Command<CMD_PAUSE>::Post(mode, pause)`.
pub(crate) fn pause(shared: &crate::services::Services, mode: PauseMode, pause: bool) -> bool {
    let p = (shared.command_post)();
    crate::command::internal_post(p, (p.session)(), CmdPause { mode, pause })
}

impl PostedCommand for CmdPause {
    type Context = crate::session::Services;
    const CMD: Commands = Commands::CMD_PAUSE;
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        if crate::session::cmd_pause(context, flags, *self) {
            out.zero();
        } else {
            cmd_error(out);
        }
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| {
            w.write_u8(self.mode.to_underlying()).write_bool(self.pause);
        })
    }
}

/// The company table the posts reach.
#[expect(unsafe_code, reason = "the process-lifetime company table")]
pub(crate) fn company(shared: &crate::services::Services) -> &'static crate::company::Services {
    let command = ((shared.command_post)().command)();
    // SAFETY: The getter returns the process-lifetime company table.
    unsafe { &*(command.company)() }
}

/// `Command<CMD_SET_COMPANY_COLOUR>::Post(LS_DEFAULT, primary, colour)`.
pub(crate) fn colour(shared: &crate::services::Services, primary: bool, colour: Colours) -> bool {
    let p = (shared.command_post)();
    crate::command::internal_post(
        p,
        company(shared).identity,
        CmdSetCompanyColour {
            scheme: crate::livery::LiveryScheme::LS_DEFAULT,
            primary,
            colour,
        },
    )
}

/// `Command<CMD_SET_COMPANY_MANAGER_FACE>::SendNet(STR_NULL, company, cmf.style, cmf.bits)`:
/// send the command without testing it locally.
pub(crate) fn send_company_manager_face(
    shared: &crate::services::Services,
    company: CompanyID,
    cmf: &CompanyManagerFace,
) {
    let data = EndianBufferWriter::from_value(|w| {
        w.write_u32(cmf.style).write_u32(cmf.bits);
    });
    crate::network_command::send_command(
        ((shared.command_post)().network)(),
        Commands::CMD_SET_COMPANY_MANAGER_FACE,
        STR_NULL,
        std::ptr::null(),
        company,
        ByteSpan::of(&data),
    );
}

impl PostedCommand for CmdSetCompanyColour {
    type Context = crate::company_identity::Services;
    const CMD: Commands = Commands::CMD_SET_COMPANY_COLOUR;
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::company_identity::cmd_set_company_colour(context, out, flags, *self);
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| {
            w.write_u8(self.scheme.to_underlying())
                .write_bool(self.primary)
                .write_u8(self.colour.to_underlying());
        })
    }
}

/// `Command<CMD_CLEAR_ORDER_BACKUP>::Post(tile, user_id)`.
pub(crate) fn clear_order_backup(
    orders: &'static crate::orders::Leaves,
    tile: TileIndex,
    user_id: ClientID,
) -> bool {
    let p = (orders.shared().command_post)();
    crate::command::internal_post(p, orders, CmdClearOrderBackup { tile, user_id })
}

/// `Command<CMD_CLEAR_ORDER_BACKUP>::Unsafe<CommandCallback>(STR_NULL, nullptr, true, false,
/// tile, {tile, user_id})`.
pub(crate) fn clear_order_backup_unsafe(
    orders: &crate::orders::Leaves,
    tile: TileIndex,
    user_id: ClientID,
) {
    let p = (orders.shared().command_post)();
    crate::command::execute_unsafe(p, orders, tile, CmdClearOrderBackup { tile, user_id });
}

impl PostedCommand for CmdClearOrderBackup {
    type Context = crate::orders::Leaves;
    const CMD: Commands = Commands::CMD_CLEAR_ORDER_BACKUP;
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::orders::cmd_clear_order_backup(context, out, flags, *self);
    }
    fn tile(&self) -> TileIndex {
        self.tile
    }
    fn set_client_ids(&mut self) {
        set_client_id(&mut self.user_id);
    }
    fn all_client_ids_set(&self) -> bool {
        self.user_id != ClientID::INVALID_CLIENT_ID
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| {
            w.write_u32(self.tile.base())
                .write_u32(self.user_id.to_underlying());
        })
    }
}

/// `SetClientIdHelper`: helper to process a single `ClientID` argument.
fn set_client_id(data: &mut ClientID) {
    if *data == ClientID::INVALID_CLIENT_ID {
        *data = ClientID::CLIENT_ID_SERVER;
    }
}

/// The procedure of `CMD_COMPANY_CTRL`: `CmdCompanyCtrl` over the ownership scratch
/// `RustTileOwnerContext` builds, its three results constructed in order and destroyed in
/// reverse.
#[allow(
    unsafe_code,
    reason = "the call-local native results and process-lifetime tables"
)]
fn control_cost(s: &CommandServices, out: Cost<'_>, flags: DoCommandFlags, args: CmdCompanyCtrl) {
    // SAFETY: Each result stays native and live for the synchronous procedure; the getters
    // return process-lifetime tables.
    unsafe {
        crate::command::with_cost(s.cost, |cost| {
            crate::command::with_cost(s.cost, |ret| {
                crate::command::with_cost(s.cost, |error| {
                    let road = crate::road_cmd::CommandContext {
                        services: (s.shared.road_commands)(),
                        cost: cost.0,
                        ret: ret.0,
                    };
                    let context = crate::tile_owner::Context {
                        services: (*(*(s.landscape_commands)()).tile_procs).owners,
                        cost: cost.0,
                        ret: ret.0,
                        error: error.0,
                        road: &raw const road,
                    };
                    // Human creation and deletion never reach `AI::StartNew`, so no exception
                    // slot is needed.
                    let _ = crate::company::cmd_company_ctrl(
                        &*(s.company)(),
                        &context,
                        out,
                        std::ptr::null_mut(),
                        flags,
                        args,
                    );
                });
            });
        });
    }
}

impl PostedCommand for CmdCompanyCtrl {
    type Context = CommandServices;
    const CMD: Commands = Commands::CMD_COMPANY_CTRL;
    /// `CmdCompanyCtrl` executed for a `Post`; human creation and deletion never request the
    /// AI startup action, so the call needs no exception slot.
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        control_cost(context, out, flags, *self);
    }
    fn set_client_ids(&mut self) {
        set_client_id(&mut self.client_id);
    }
    fn all_client_ids_set(&self) -> bool {
        self.client_id != ClientID::INVALID_CLIENT_ID
    }
    fn pack(&self) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| {
            w.write_u8(self.cca.to_underlying())
                .write_u8(self.company_id.base())
                .write_u8(self.reason.to_underlying())
                .write_u32(self.client_id.to_underlying());
        })
    }
}

/// `Command<CMD_COMPANY_CTRL>::Post(cca, company_id, reason, client_id)`.
fn control(shared: &crate::services::Services, args: CmdCompanyCtrl) -> bool {
    let p = (shared.command_post)();
    crate::command::internal_post(p, (p.command)(), args)
}

/// `Command<CMD_COMPANY_CTRL>::Post(CCA_NEW, INVALID_COMPANY, CRR_NONE, client)`.
pub(crate) fn new_company(shared: &crate::services::Services, client: ClientID) -> bool {
    control(
        shared,
        CmdCompanyCtrl {
            cca: CompanyCtrlAction::CCA_NEW,
            company_id: CompanyID::Invalid,
            reason: CompanyRemoveReason::CRR_NONE,
            client_id: client,
        },
    )
}

/// `Command<CMD_COMPANY_CTRL>::Post(CCA_DELETE, company, CRR_BANKRUPT, INVALID_CLIENT_ID)`.
pub(crate) fn delete_company(shared: &crate::services::Services, company: CompanyID) -> bool {
    control(
        shared,
        CmdCompanyCtrl {
            cca: CompanyCtrlAction::CCA_DELETE,
            company_id: company,
            reason: CompanyRemoveReason::CRR_BANKRUPT,
            client_id: ClientID::INVALID_CLIENT_ID,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes each argument struct packs, written out from `misc/endian_buffer.hpp`: a
    /// `bool` as one byte, an enum or strong type through its base, and each value of more
    /// than one byte in little-endian order.
    #[test]
    fn arguments_pack_as_the_endian_buffer_writes_them() {
        let pause = CmdPause {
            mode: PauseMode::LinkGraph,
            pause: true,
        };
        assert_eq!(pause.pack(), [PauseMode::LinkGraph.to_underlying(), 1]);

        let colour = CmdSetCompanyColour {
            scheme: crate::livery::LiveryScheme::from_underlying(3),
            primary: false,
            colour: Colours::from_underlying(9),
        };
        assert_eq!(colour.pack(), [3, 0, 9]);

        let control = CmdCompanyCtrl {
            cca: CompanyCtrlAction::CCA_DELETE,
            company_id: CompanyID::from_base(5),
            reason: CompanyRemoveReason::CRR_BANKRUPT,
            client_id: ClientID::from_underlying(0x0102_0304),
        };
        assert_eq!(control.pack(), [2, 5, 2, 0x04, 0x03, 0x02, 0x01]);

        let backup = CmdClearOrderBackup {
            tile: TileIndex::from_base(0x00AB_CDEF),
            user_id: ClientID::from_underlying(0x1234),
        };
        assert_eq!(
            backup.pack(),
            [0xEF, 0xCD, 0xAB, 0x00, 0x34, 0x12, 0x00, 0x00]
        );
    }
}
