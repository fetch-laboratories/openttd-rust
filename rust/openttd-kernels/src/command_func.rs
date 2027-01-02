/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functions related to commands (`command_func.h`).
use crate::command_type::{CommandFlag, CommandFlags, DoCommandFlag, DoCommandFlags};

/// `CommandFlagsToDCFlags`: extracts the DC flags needed for `DoCommand` from the flags
/// returned by `GetCommandFlags`. `cmd_flags` are the flags from `GetCommandFlags`; the
/// result is the flags for `DoCommand`.
pub(crate) const fn command_flags_to_dc_flags(cmd_flags: CommandFlags) -> DoCommandFlags {
    let mut flags = DoCommandFlags::EMPTY;
    if cmd_flags.test(CommandFlag::NoWater) {
        flags = flags.set(DoCommandFlag::NoWater);
    }
    if cmd_flags.test(CommandFlag::Auto) {
        flags = flags.set(DoCommandFlag::Auto);
    }
    if cmd_flags.test(CommandFlag::AllTiles) {
        flags = flags.set(DoCommandFlag::AllTiles);
    }
    flags
}

/// `CMD_ERROR`: define a default return value for a failed command.
///
/// This variable contains a `CommandCost` object with is declared as "failed".
/// Other functions just need to return this error if there is an error,
/// which doesn't need to specific by a `StringID`.
pub(crate) fn cmd_error(cost: &mut crate::command_type::CommandCost) {
    cost.error(crate::strings_type::StringID::INVALID_STRING_ID);
}
