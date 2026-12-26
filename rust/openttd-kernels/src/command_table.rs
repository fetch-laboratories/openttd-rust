/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The table of every command in the order of `CMD_*`: `command.cpp`'s
//! `MakeCommandsFromTraits` and `network_command.cpp`'s `MakeDispatchTable`, for a caller that
//! has the command as a number and its arguments as bytes, namely the network's queue and the
//! native `Command<cmd>`. A command's flags, type and name stay in the native traits, read
//! through [`crate::services::CommandServices`].

use crate::command::{CommandPosting, Posting};
use crate::command_type::Commands;
use crate::endian_buffer::{CommandResults, EndianBufferReader, PackCommand, UnpackCommand};
use crate::strings_type::EncodedStr;

/// What [`Entry::unpack`] calls with a command.
type Visitor<'a> = &'a mut dyn FnMut(&mut dyn CommandPosting);

/// One command.
pub(crate) struct Entry {
    /// The command.
    cmd: Commands,
    /// `CommandFlag::Location`: the command has implicit location argument.
    pub(crate) location: bool,
    /// The original types of `CommandTraits<cmd>::Args`.
    pub(crate) args: &'static [&'static str],
    /// The original types of `CommandTraits<cmd>::RetTypes`.
    pub(crate) results: &'static [&'static str],
    /// Reads the arguments from their bytes and visits the command with them.
    visit: fn(&[u8], Visitor<'_>),
}

impl Entry {
    /// `EndianBufferReader::ToValue<CommandTraits<cmd>::Args>(data)`, then `visit` with the
    /// arguments, whose strings `data` holds.
    pub(crate) fn unpack(&self, data: &[u8], mut visit: impl FnMut(&mut dyn CommandPosting)) {
        (self.visit)(data, &mut visit);
    }
}

/// The [`Entry`] of each argument struct.
macro_rules! entries {
    ($($args:ty,)+) => {
        [$(Entry {
            cmd: <$args as PackCommand>::CMD,
            location: <$args as PackCommand>::LOCATION,
            args: <$args as UnpackCommand<'_>>::TYPES,
            results: <<$args as PackCommand>::Results as CommandResults>::TYPES,
            visit: |data, visit| {
                let args = <$args as UnpackCommand<'_>>::unpack(&mut EndianBufferReader::new(data));
                visit(&mut Posting::new(args));
            },
        }),+]
    };
}

/// Hands every command's argument struct, in the order of `CMD_*`, to the macro `$with`.
macro_rules! every_command {
    ($with:ident) => {
        $with![
            crate::rail_cmd::CmdBuildRailroadTrack,
            crate::rail_cmd::CmdRemoveRailroadTrack,
            crate::rail_cmd::CmdBuildSingleRail,
            crate::rail_cmd::CmdRemoveSingleRail,
            crate::landscape_cmd::CmdLandscapeClear,
            crate::tunnelbridge_cmd::CmdBuildBridge,
            crate::station_cmd::CmdBuildRailStation,
            crate::rail_cmd::CmdBuildTrainDepot,
            crate::rail_cmd::CmdBuildSingleSignal,
            crate::rail_cmd::CmdRemoveSingleSignal,
            crate::landscape_cmd::CmdTerraformLand,
            crate::objects::CmdBuildObject,
            crate::objects::CmdBuildObjectArea,
            crate::tunnelbridge_cmd::CmdBuildTunnel,
            crate::station_cmd::CmdRemoveFromRailStation,
            crate::rail_cmd::CmdConvertRail,
            crate::station_cmd::waypoint::CmdBuildRailWaypoint,
            crate::station_cmd::waypoint::CmdRenameWaypoint<&[u8]>,
            crate::station_cmd::waypoint::CmdMoveWaypointName,
            crate::station_cmd::CmdRemoveFromRailWaypoint,
            crate::station_cmd::waypoint::CmdBuildRoadWaypoint,
            crate::station_cmd::CmdRemoveFromRoadWaypoint,
            crate::station_cmd::CmdBuildRoadStop,
            crate::station_cmd::CmdRemoveRoadStop,
            crate::road_cmd::CmdBuildLongRoad,
            crate::road_cmd::CmdRemoveLongRoad,
            crate::road_cmd::CmdBuildRoad,
            crate::road_cmd::CmdBuildRoadDepot,
            crate::road_cmd::CmdConvertRoad,
            crate::station_cmd::CmdBuildAirport,
            crate::station_cmd::CmdBuildDock,
            crate::water_cmd::CmdBuildShipDepot,
            crate::station_cmd::waypoint::CmdBuildBuoy,
            crate::trees::CmdPlantTree,
            crate::vehicle_transactions::build::CmdBuildVehicle,
            crate::vehicle_transactions::CmdSellVehicle,
            crate::vehicle_transactions::refit::CmdRefitVehicle,
            crate::vehicle_transactions::mass::CmdSendVehicleToDepot,
            crate::engine::CmdSetVehicleVisibility,
            crate::vehicle_transactions::rail::CmdMoveRailVehicle,
            crate::train::CmdForceTrainProceed,
            crate::train::CmdReverseTrainDirection,
            crate::orders::CmdClearOrderBackup,
            crate::orders::CmdModifyOrder,
            crate::orders::CmdSkipToOrder,
            crate::orders::CmdDeleteOrder,
            crate::orders::CmdInsertOrder,
            crate::vehicle_transactions::CmdChangeServiceInt,
            crate::industry::transaction::CmdBuildIndustry,
            crate::industry::commands::CmdIndustrySetFlags,
            crate::industry::commands::CmdIndustrySetExclusivity,
            crate::industry::commands::CmdIndustrySetText<EncodedStr<'_>>,
            crate::industry::commands::CmdIndustrySetProduction<EncodedStr<'_>>,
            crate::company_identity::CmdSetCompanyManagerFace,
            crate::company_identity::CmdSetCompanyColour,
            crate::company::CmdIncreaseLoan,
            crate::company::CmdDecreaseLoan,
            crate::company::CmdSetCompanyMaxLoan,
            crate::engine::CmdWantEnginePreview,
            crate::engine::CmdEngineCtrl,
            crate::vehicle_transactions::CmdRenameVehicle<&[u8]>,
            crate::engine::CmdRenameEngine<'_>,
            crate::company_identity::CmdRenameCompany<'_>,
            crate::company_identity::CmdRenamePresident<'_>,
            crate::station_cmd::CmdRenameStation<&[u8]>,
            crate::station_cmd::CmdMoveStationName,
            crate::depot_cmd::CmdRenameDepot<&[u8]>,
            crate::signs_cmd::CmdPlaceSign<&[u8]>,
            crate::signs_cmd::CmdRenameSign<&[u8]>,
            crate::signs_cmd::CmdMoveSign,
            crate::road::CmdTurnRoadVeh,
            crate::session::CmdPause,
            crate::company::CmdBuyCompany,
            crate::town::founding::CmdFoundTown<&[u8]>,
            crate::town::founding::CmdRenameTown<&[u8]>,
            crate::town::commands::CmdDoTownAction,
            crate::town::commands::CmdTownCargoGoal,
            crate::town::commands::CmdTownGrowthRate,
            crate::town::commands::CmdTownRating,
            crate::town::commands::CmdTownSetText<EncodedStr<'_>>,
            crate::town::commands::CmdExpandTown,
            crate::town::commands::CmdDeleteTown,
            crate::town::house::CmdPlaceHouse,
            crate::orders::CmdOrderRefit,
            crate::orders::CmdCloneOrder,
            crate::landscape_cmd::CmdClearArea,
            crate::misc_cmd::CmdMoneyCheat,
            crate::company::CmdChangeBankBalance,
            crate::water_cmd::CmdBuildCanal,
            crate::subsidy::CmdCreateSubsidy,
            crate::company::CmdCompanyCtrl,
            crate::company::CmdCompanyAllowListCtrl<&[u8]>,
            crate::news_cmd::CmdCustomNewsItem<'_>,
            crate::objectives::CmdCreateGoal<EncodedStr<'_>>,
            crate::objectives::CmdRemoveGoal,
            crate::objectives::CmdSetGoalDestination,
            crate::objectives::CmdSetGoalText<EncodedStr<'_>>,
            crate::objectives::CmdSetGoalProgress<EncodedStr<'_>>,
            crate::objectives::CmdSetGoalCompleted,
            crate::objectives::CmdGoalQuestion<EncodedStr<'_>>,
            crate::objectives::CmdGoalQuestionAnswer,
            crate::objectives::CmdCreateStoryPage<EncodedStr<'_>>,
            crate::objectives::CmdCreateStoryPageElement<EncodedStr<'_>>,
            crate::objectives::CmdUpdateStoryPageElement<EncodedStr<'_>>,
            crate::objectives::CmdSetStoryPageTitle<EncodedStr<'_>>,
            crate::objectives::CmdSetStoryPageDate,
            crate::objectives::CmdShowStoryPage,
            crate::objectives::CmdRemoveStoryPage,
            crate::objectives::CmdRemoveStoryPageElement,
            crate::viewport_cmd::CmdScrollViewport,
            crate::objectives::CmdStoryPageButton,
            crate::landscape_cmd::CmdLevelLand,
            crate::water_cmd::CmdBuildLock,
            crate::rail_cmd::CmdBuildSignalTrack,
            crate::rail_cmd::CmdRemoveSignalTrack,
            crate::company::CmdGiveMoney,
            crate::settings_table::CmdChangeSetting<&[u8]>,
            crate::settings_table::CmdChangeCompanySetting<&[u8]>,
            crate::fleet::transactions::CmdSetAutoReplace,
            crate::vehicle_transactions::clone::CmdCloneVehicle,
            crate::vehicle_transactions::CmdStartStopVehicle,
            crate::vehicle_transactions::mass::CmdMassStartStopVehicle,
            crate::fleet::transactions::CmdAutoreplaceVehicle,
            crate::vehicle_transactions::mass::CmdDepotSellAllVehicles,
            crate::vehicle_transactions::mass::CmdDepotMassAutoReplace,
            crate::fleet::CmdCreateGroup,
            crate::fleet::CmdDeleteGroup,
            crate::fleet::CmdAlterGroup<'_>,
            crate::fleet::CmdAddVehicleGroup,
            crate::fleet::CmdAddSharedVehicleGroup,
            crate::fleet::CmdRemoveAllVehiclesGroup,
            crate::fleet::CmdSetGroupFlag,
            crate::fleet::CmdSetGroupLivery,
            crate::orders::CmdMoveOrder,
            crate::orders::CmdChangeTimetable,
            crate::orders::CmdBulkChangeTimetable,
            crate::orders::CmdSetVehicleOnTime,
            crate::orders::CmdAutofillTimetable,
            crate::orders::CmdSetTimetableStart,
            crate::station_cmd::CmdOpenCloseAirport,
            crate::objectives::CmdCreateLeagueTable<EncodedStr<'_>>,
            crate::objectives::CmdCreateLeagueTableElement<EncodedStr<'_>>,
            crate::objectives::CmdUpdateLeagueTableElementData<EncodedStr<'_>>,
            crate::objectives::CmdUpdateLeagueTableElementScore<EncodedStr<'_>>,
            crate::objectives::CmdRemoveLeagueTableElement,
        ]
    };
}
#[cfg(test)]
pub(crate) use every_command;

/// Every command, in the order of `CMD_*`.
static ENTRIES: [Entry; Commands::CMD_END.to_underlying() as usize] = every_command!(entries);

const _: () = {
    let mut index = 0;
    while index < ENTRIES.len() {
        assert!(ENTRIES[index].cmd.to_underlying() as usize == index);
        index += 1;
    }
};

/// The entry of `cmd`, which is valid.
pub(crate) fn entry(cmd: Commands) -> &'static Entry {
    &ENTRIES[usize::from(cmd.to_underlying())]
}
