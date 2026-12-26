/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The commands Rust posts: `Command<cmd>::Post` of `CMD_PAUSE`, `CMD_SET_COMPANY_COLOUR`,
//! `CMD_COMPANY_CTRL` and `CMD_CLEAR_ORDER_BACKUP`, each an argument struct posted through
//! [`crate::command::internal_post`], the `SendNet` of `CMD_SET_COMPANY_MANAGER_FACE` and
//! `CMD_CHANGE_COMPANY_SETTING`, and the table of the posts. [`crate::settings`] posts the two
//! setting commands.
//!
//! The tables live for the process; each procedure is synchronous, and no borrow of company or
//! world state crosses a native call or a procedure that can delete a company.
use crate::command::PostedCommand;
use crate::command_func::cmd_error;
use crate::command_type::DoCommandFlags;
use crate::company::CmdCompanyCtrl;
use crate::company_identity::{CmdSetCompanyColour, CmdSetCompanyManagerFace};
use crate::company_type::{CompanyCtrlAction, CompanyID, CompanyManagerFace, CompanyRemoveReason};
use crate::endian_buffer::{PackCommand, packed};
use crate::gfx_type::Colours;
use crate::network_type::ClientID;
use crate::openttd::PauseMode;
use crate::orders::CmdClearOrderBackup;
use crate::services::{ByteSpan, CommandServices, Cost};
use crate::session::CmdPause;
use crate::settings_table::{CmdChangeCompanySetting, CmdChangeSetting};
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
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        if crate::session::cmd_pause(context, flags, *self) {
            out.zero();
        } else {
            cmd_error(out);
        }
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

/// `Command<cmd>::SendNet(STR_NULL, company, args)`: send the command without testing it locally.
fn send_net<C: PackCommand>(shared: &crate::services::Services, company: CompanyID, args: &C) {
    crate::network_command::send_command(
        ((shared.command_post)().network)(),
        C::CMD,
        STR_NULL,
        std::ptr::null(),
        company,
        ByteSpan::of(&packed(args)),
    );
}

/// `Command<CMD_SET_COMPANY_MANAGER_FACE>::SendNet(STR_NULL, company, cmf.style, cmf.bits)`.
pub(crate) fn send_company_manager_face(
    shared: &crate::services::Services,
    company: CompanyID,
    cmf: &CompanyManagerFace,
) {
    let args = CmdSetCompanyManagerFace {
        style: cmf.style,
        bits: cmf.bits,
    };
    send_net(shared, company, &args);
}

/// `Command<CMD_CHANGE_COMPANY_SETTING>::SendNet(STR_NULL, company, name, value)`.
pub(crate) fn send_company_setting(
    shared: &crate::services::Services,
    company: CompanyID,
    name: &[u8],
    value: i32,
) {
    send_net(shared, company, &CmdChangeCompanySetting { name, value });
}

impl PostedCommand for CmdChangeSetting<&[u8]> {
    type Context = crate::settings_table::Services;
    fn proc(&self, _: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::settings_table::cmd_change_setting(out, flags, *self);
    }
}

impl PostedCommand for CmdChangeCompanySetting<&[u8]> {
    type Context = crate::settings_table::Services;
    fn proc(&self, _: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::settings_table::cmd_change_company_setting(out, flags, *self);
    }
}

impl PostedCommand for CmdSetCompanyColour {
    type Context = crate::company_identity::Services;
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::company_identity::cmd_set_company_colour(context, out, flags, *self);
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
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        crate::orders::cmd_clear_order_backup(context, out, flags, *self);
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
    /// `CmdCompanyCtrl` executed for a `Post`; human creation and deletion never request the
    /// AI startup action, so the call needs no exception slot.
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags) {
        control_cost(context, out, flags, *self);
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
