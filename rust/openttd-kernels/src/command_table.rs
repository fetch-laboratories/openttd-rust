/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The table of every command in the order of `CMD_*`: `command.cpp`'s
//! `MakeCommandsFromTraits` (`_command_proc_table`, `IsValidCommand`, `GetCommandFlags`,
//! `GetCommandName`, `GetCommandType`) and `network_command.cpp`'s `MakeDispatchTable`, for
//! runtime trait queries and for callers that have a command as a number and its arguments as
//! bytes, namely the network's queue and the native `Command<cmd>`.

use crate::command::{CommandPosting, Posting};
use crate::command_type::{CommandFlag, CommandFlags, CommandType, Commands};
use crate::endian_buffer::{CommandResults, EndianBufferReader, PackCommand, UnpackCommand};
use crate::services_assert::native_assert;
use crate::strings_type::EncodedStr;

/// What [`Entry::unpack`] calls with a command.
type Visitor<'a> = &'a mut dyn FnMut(&mut dyn CommandPosting);

/// One command (`CommandInfo` of `command.cpp` plus its unpack dispatch).
pub(crate) struct Entry {
    /// The command.
    cmd: Commands,
    /// A human readable name for the procedure.
    pub(crate) name: &'static str,
    /// The (command) flags that apply to this command.
    pub(crate) flags: CommandFlags,
    /// The type of command.
    pub(crate) r#type: CommandType,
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

/// Build a [`CommandFlags`] bitset from its elements at compile time.
const fn cmd_flags(flags: &[CommandFlag]) -> CommandFlags {
    let mut set = CommandFlags::EMPTY;
    let mut i = 0;
    while i < flags.len() {
        set = set.set(flags[i]);
        i += 1;
    }
    set
}

/// The [`Entry`] of each command row.
macro_rules! entries {
    ($(($args:ty, $name:literal, $flags:expr, $type:expr),)+) => {
        [$(Entry {
            cmd: <$args as PackCommand>::CMD,
            name: $name,
            flags: cmd_flags($flags),
            r#type: $type,
            args: <$args as UnpackCommand<'_>>::TYPES,
            results: <<$args as PackCommand>::Results as CommandResults>::TYPES,
            visit: |data, visit| {
                let args = <$args as UnpackCommand<'_>>::unpack(&mut EndianBufferReader::new(data));
                visit(&mut Posting::new(args));
            },
        }),+]
    };
}

/// The `PackCommand::LOCATION` flag of each command row, in `CMD_*` order.
macro_rules! locations {
    ($(($args:ty, $_name:literal, $_flags:expr, $_type:expr),)+) => {
        [$(<$args as PackCommand>::LOCATION),+]
    };
}

/// Hands every command's argument struct and runtime traits, in the order of `CMD_*`, to `$with`.
macro_rules! every_command {
    ($with:ident) => {
        $with![
            (
                crate::rail_cmd::CmdBuildRailroadTrack,
                "CmdBuildRailroadTrack",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdRemoveRailroadTrack,
                "CmdRemoveRailroadTrack",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdBuildSingleRail,
                "CmdBuildSingleRail",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdRemoveSingleRail,
                "CmdRemoveSingleRail",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::landscape_cmd::CmdLandscapeClear,
                "CmdLandscapeClear",
                &[CommandFlag::Deity],
                CommandType::LandscapeConstruction
            ),
            (
                crate::tunnelbridge_cmd::CmdBuildBridge,
                "CmdBuildBridge",
                &[CommandFlag::Deity, CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdBuildRailStation,
                "CmdBuildRailStation",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdBuildTrainDepot,
                "CmdBuildTrainDepot",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdBuildSingleSignal,
                "CmdBuildSingleSignal",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdRemoveSingleSignal,
                "CmdRemoveSingleSignal",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::landscape_cmd::CmdTerraformLand,
                "CmdTerraformLand",
                &[CommandFlag::AllTiles, CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::objects::CmdBuildObject,
                "CmdBuildObject",
                &[CommandFlag::Deity, CommandFlag::NoWater, CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::objects::CmdBuildObjectArea,
                "CmdBuildObjectArea",
                &[
                    CommandFlag::Deity,
                    CommandFlag::NoWater,
                    CommandFlag::NoTest,
                    CommandFlag::Auto,
                ],
                CommandType::LandscapeConstruction
            ),
            (
                crate::tunnelbridge_cmd::CmdBuildTunnel,
                "CmdBuildTunnel",
                &[CommandFlag::Deity, CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdRemoveFromRailStation,
                "CmdRemoveFromRailStation",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdConvertRail,
                "CmdConvertRail",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::waypoint::CmdBuildRailWaypoint,
                "CmdBuildRailWaypoint",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::waypoint::CmdRenameWaypoint<&[u8]>,
                "CmdRenameWaypoint",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::station_cmd::waypoint::CmdMoveWaypointName,
                "CmdMoveWaypointName",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::station_cmd::CmdRemoveFromRailWaypoint,
                "CmdRemoveFromRailWaypoint",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::waypoint::CmdBuildRoadWaypoint,
                "CmdBuildRoadWaypoint",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdRemoveFromRoadWaypoint,
                "CmdRemoveFromRoadWaypoint",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdBuildRoadStop,
                "CmdBuildRoadStop",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdRemoveRoadStop,
                "CmdRemoveRoadStop",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::road_cmd::CmdBuildLongRoad,
                "CmdBuildLongRoad",
                &[CommandFlag::Auto, CommandFlag::NoWater, CommandFlag::Deity],
                CommandType::LandscapeConstruction
            ),
            // towns may disallow removing road bits (as they are connected) in test, but in exec they're removed and thus removing is allowed.
            (
                crate::road_cmd::CmdRemoveLongRoad,
                "CmdRemoveLongRoad",
                &[CommandFlag::Auto, CommandFlag::NoTest],
                CommandType::LandscapeConstruction
            ),
            (
                crate::road_cmd::CmdBuildRoad,
                "CmdBuildRoad",
                &[CommandFlag::Auto, CommandFlag::NoWater, CommandFlag::Deity],
                CommandType::LandscapeConstruction
            ),
            (
                crate::road_cmd::CmdBuildRoadDepot,
                "CmdBuildRoadDepot",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::road_cmd::CmdConvertRoad,
                "CmdConvertRoad",
                &[],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdBuildAirport,
                "CmdBuildAirport",
                &[CommandFlag::Auto, CommandFlag::NoWater],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::CmdBuildDock,
                "CmdBuildDock",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::water_cmd::CmdBuildShipDepot,
                "CmdBuildShipDepot",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::station_cmd::waypoint::CmdBuildBuoy,
                "CmdBuildBuoy",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::trees::CmdPlantTree,
                "CmdPlantTree",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::vehicle_transactions::build::CmdBuildVehicle,
                "CmdBuildVehicle",
                &[CommandFlag::ClientID],
                CommandType::VehicleConstruction
            ),
            (
                crate::vehicle_transactions::CmdSellVehicle,
                "CmdSellVehicle",
                &[CommandFlag::ClientID, CommandFlag::Location],
                CommandType::VehicleConstruction
            ),
            (
                crate::vehicle_transactions::refit::CmdRefitVehicle,
                "CmdRefitVehicle",
                &[CommandFlag::Location],
                CommandType::VehicleConstruction
            ),
            (
                crate::vehicle_transactions::mass::CmdSendVehicleToDepot,
                "CmdSendVehicleToDepot",
                &[],
                CommandType::VehicleManagement
            ),
            (
                crate::engine::CmdSetVehicleVisibility,
                "CmdSetVehicleVisibility",
                &[],
                CommandType::CompanySetting
            ),
            (
                crate::vehicle_transactions::rail::CmdMoveRailVehicle,
                "CmdMoveRailVehicle",
                &[CommandFlag::Location],
                CommandType::VehicleConstruction
            ),
            (
                crate::train::CmdForceTrainProceed,
                "CmdForceTrainProceed",
                &[CommandFlag::Location],
                CommandType::VehicleManagement
            ),
            (
                crate::train::CmdReverseTrainDirection,
                "CmdReverseTrainDirection",
                &[CommandFlag::Location],
                CommandType::VehicleManagement
            ),
            (
                crate::orders::CmdClearOrderBackup,
                "CmdClearOrderBackup",
                &[CommandFlag::ClientID],
                CommandType::ServerSetting
            ),
            (
                crate::orders::CmdModifyOrder,
                "CmdModifyOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdSkipToOrder,
                "CmdSkipToOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdDeleteOrder,
                "CmdDeleteOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdInsertOrder,
                "CmdInsertOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::vehicle_transactions::CmdChangeServiceInt,
                "CmdChangeServiceInt",
                &[],
                CommandType::VehicleManagement
            ),
            (
                crate::industry::transaction::CmdBuildIndustry,
                "CmdBuildIndustry",
                &[CommandFlag::Deity],
                CommandType::LandscapeConstruction
            ),
            (
                crate::industry::commands::CmdIndustrySetFlags,
                "CmdIndustrySetFlags",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::industry::commands::CmdIndustrySetExclusivity,
                "CmdIndustrySetExclusivity",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::industry::commands::CmdIndustrySetText<EncodedStr<'_>>,
                "CmdIndustrySetText",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::industry::commands::CmdIndustrySetProduction<EncodedStr<'_>>,
                "CmdIndustrySetProduction",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::company_identity::CmdSetCompanyManagerFace,
                "CmdSetCompanyManagerFace",
                &[],
                CommandType::CompanySetting
            ),
            (
                crate::company_identity::CmdSetCompanyColour,
                "CmdSetCompanyColour",
                &[],
                CommandType::CompanySetting
            ),
            (
                crate::company::CmdIncreaseLoan,
                "CmdIncreaseLoan",
                &[],
                CommandType::MoneyManagement
            ),
            (
                crate::company::CmdDecreaseLoan,
                "CmdDecreaseLoan",
                &[],
                CommandType::MoneyManagement
            ),
            (
                crate::company::CmdSetCompanyMaxLoan,
                "CmdSetCompanyMaxLoan",
                &[CommandFlag::Deity],
                CommandType::MoneyManagement
            ),
            (
                crate::engine::CmdWantEnginePreview,
                "CmdWantEnginePreview",
                &[],
                CommandType::VehicleManagement
            ),
            (
                crate::engine::CmdEngineCtrl,
                "CmdEngineCtrl",
                &[CommandFlag::Deity],
                CommandType::VehicleManagement
            ),
            (
                crate::vehicle_transactions::CmdRenameVehicle<&[u8]>,
                "CmdRenameVehicle",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::engine::CmdRenameEngine<'_>,
                "CmdRenameEngine",
                &[CommandFlag::Server],
                CommandType::OtherManagement
            ),
            (
                crate::company_identity::CmdRenameCompany<'_>,
                "CmdRenameCompany",
                &[],
                CommandType::CompanySetting
            ),
            (
                crate::company_identity::CmdRenamePresident<'_>,
                "CmdRenamePresident",
                &[],
                CommandType::CompanySetting
            ),
            (
                crate::station_cmd::CmdRenameStation<&[u8]>,
                "CmdRenameStation",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::station_cmd::CmdMoveStationName,
                "CmdMoveStationName",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::depot_cmd::CmdRenameDepot<&[u8]>,
                "CmdRenameDepot",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::signs_cmd::CmdPlaceSign<&[u8]>,
                "CmdPlaceSign",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::signs_cmd::CmdRenameSign<&[u8]>,
                "CmdRenameSign",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::signs_cmd::CmdMoveSign,
                "CmdMoveSign",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::road::CmdTurnRoadVeh,
                "CmdTurnRoadVeh",
                &[CommandFlag::Location],
                CommandType::VehicleManagement
            ),
            (
                crate::session::CmdPause,
                "CmdPause",
                &[CommandFlag::Server, CommandFlag::NoEst],
                CommandType::ServerSetting
            ),
            (
                crate::company::CmdBuyCompany,
                "CmdBuyCompany",
                &[],
                CommandType::MoneyManagement
            ),
            // founding random town can fail only in exec run
            (
                crate::town::founding::CmdFoundTown<&[u8]>,
                "CmdFoundTown",
                &[CommandFlag::Deity, CommandFlag::NoTest],
                CommandType::LandscapeConstruction
            ),
            (
                crate::town::founding::CmdRenameTown<&[u8]>,
                "CmdRenameTown",
                &[CommandFlag::Deity, CommandFlag::Server],
                CommandType::OtherManagement
            ),
            (
                crate::town::commands::CmdDoTownAction,
                "CmdDoTownAction",
                &[CommandFlag::Location],
                CommandType::LandscapeConstruction
            ),
            (
                crate::town::commands::CmdTownCargoGoal,
                "CmdTownCargoGoal",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::town::commands::CmdTownGrowthRate,
                "CmdTownGrowthRate",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::town::commands::CmdTownRating,
                "CmdTownRating",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::town::commands::CmdTownSetText<EncodedStr<'_>>,
                "CmdTownSetText",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::town::commands::CmdExpandTown,
                "CmdExpandTown",
                &[CommandFlag::Deity],
                CommandType::LandscapeConstruction
            ),
            (
                crate::town::commands::CmdDeleteTown,
                "CmdDeleteTown",
                &[CommandFlag::Offline],
                CommandType::LandscapeConstruction
            ),
            (
                crate::town::house::CmdPlaceHouse,
                "CmdPlaceHouse",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::orders::CmdOrderRefit,
                "CmdOrderRefit",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdCloneOrder,
                "CmdCloneOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            // destroying multi-tile houses makes town rating differ between test and execution
            (
                crate::landscape_cmd::CmdClearArea,
                "CmdClearArea",
                &[CommandFlag::NoTest],
                CommandType::LandscapeConstruction
            ),
            (
                crate::misc_cmd::CmdMoneyCheat,
                "CmdMoneyCheat",
                &[CommandFlag::Offline, CommandFlag::NoEst],
                CommandType::Cheat
            ),
            (
                crate::company::CmdChangeBankBalance,
                "CmdChangeBankBalance",
                &[CommandFlag::Deity],
                CommandType::MoneyManagement
            ),
            (
                crate::water_cmd::CmdBuildCanal,
                "CmdBuildCanal",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::subsidy::CmdCreateSubsidy,
                "CmdCreateSubsidy",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::company::CmdCompanyCtrl,
                "CmdCompanyCtrl",
                &[
                    CommandFlag::Spectator,
                    CommandFlag::ClientID,
                    CommandFlag::NoEst,
                ],
                CommandType::ServerSetting
            ),
            (
                crate::company::CmdCompanyAllowListCtrl<&[u8]>,
                "CmdCompanyAllowListCtrl",
                &[CommandFlag::NoEst],
                CommandType::ServerSetting
            ),
            (
                crate::news_cmd::CmdCustomNewsItem<'_>,
                "CmdCustomNewsItem",
                &[CommandFlag::StrCtrl, CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdCreateGoal<EncodedStr<'_>>,
                "CmdCreateGoal",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdRemoveGoal,
                "CmdRemoveGoal",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetGoalDestination,
                "CmdSetGoalDestination",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetGoalText<EncodedStr<'_>>,
                "CmdSetGoalText",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetGoalProgress<EncodedStr<'_>>,
                "CmdSetGoalProgress",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetGoalCompleted,
                "CmdSetGoalCompleted",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdGoalQuestion<EncodedStr<'_>>,
                "CmdGoalQuestion",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdGoalQuestionAnswer,
                "CmdGoalQuestionAnswer",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdCreateStoryPage<EncodedStr<'_>>,
                "CmdCreateStoryPage",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdCreateStoryPageElement<EncodedStr<'_>>,
                "CmdCreateStoryPageElement",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdUpdateStoryPageElement<EncodedStr<'_>>,
                "CmdUpdateStoryPageElement",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetStoryPageTitle<EncodedStr<'_>>,
                "CmdSetStoryPageTitle",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdSetStoryPageDate,
                "CmdSetStoryPageDate",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdShowStoryPage,
                "CmdShowStoryPage",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdRemoveStoryPage,
                "CmdRemoveStoryPage",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdRemoveStoryPageElement,
                "CmdRemoveStoryPageElement",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::viewport_cmd::CmdScrollViewport,
                "CmdScrollViewport",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdStoryPageButton,
                "CmdStoryPageButton",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
            // test run might clear tiles multiple times, in execution that only happens once
            (
                crate::landscape_cmd::CmdLevelLand,
                "CmdLevelLand",
                &[
                    CommandFlag::AllTiles,
                    CommandFlag::Auto,
                    CommandFlag::NoTest,
                ],
                CommandType::LandscapeConstruction
            ),
            (
                crate::water_cmd::CmdBuildLock,
                "CmdBuildLock",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdBuildSignalTrack,
                "CmdBuildSignalTrack",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::rail_cmd::CmdRemoveSignalTrack,
                "CmdRemoveSignalTrack",
                &[CommandFlag::Auto],
                CommandType::LandscapeConstruction
            ),
            (
                crate::company::CmdGiveMoney,
                "CmdGiveMoney",
                &[],
                CommandType::MoneyManagement
            ),
            (
                crate::settings_table::CmdChangeSetting<&[u8]>,
                "CmdChangeSetting",
                &[CommandFlag::Server, CommandFlag::NoEst],
                CommandType::ServerSetting
            ),
            (
                crate::settings_table::CmdChangeCompanySetting<&[u8]>,
                "CmdChangeCompanySetting",
                &[CommandFlag::NoEst],
                CommandType::CompanySetting
            ),
            (
                crate::fleet::transactions::CmdSetAutoReplace,
                "CmdSetAutoReplace",
                &[],
                CommandType::VehicleManagement
            ),
            // NewGRF callbacks influence building and refitting making it impossible to correctly estimate the cost
            (
                crate::vehicle_transactions::clone::CmdCloneVehicle,
                "CmdCloneVehicle",
                &[CommandFlag::NoTest],
                CommandType::VehicleConstruction
            ),
            (
                crate::vehicle_transactions::CmdStartStopVehicle,
                "CmdStartStopVehicle",
                &[CommandFlag::Location],
                CommandType::VehicleManagement
            ),
            (
                crate::vehicle_transactions::mass::CmdMassStartStopVehicle,
                "CmdMassStartStopVehicle",
                &[],
                CommandType::VehicleManagement
            ),
            (
                crate::fleet::transactions::CmdAutoreplaceVehicle,
                "CmdAutoreplaceVehicle",
                &[],
                CommandType::VehicleManagement
            ),
            (
                crate::vehicle_transactions::mass::CmdDepotSellAllVehicles,
                "CmdDepotSellAllVehicles",
                &[],
                CommandType::VehicleConstruction
            ),
            (
                crate::vehicle_transactions::mass::CmdDepotMassAutoReplace,
                "CmdDepotMassAutoReplace",
                &[],
                CommandType::VehicleConstruction
            ),
            (
                crate::fleet::CmdCreateGroup,
                "CmdCreateGroup",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdDeleteGroup,
                "CmdDeleteGroup",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdAlterGroup<'_>,
                "CmdAlterGroup",
                &[],
                CommandType::OtherManagement
            ),
            (
                crate::fleet::CmdAddVehicleGroup,
                "CmdAddVehicleGroup",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdAddSharedVehicleGroup,
                "CmdAddSharedVehicleGroup",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdRemoveAllVehiclesGroup,
                "CmdRemoveAllVehiclesGroup",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdSetGroupFlag,
                "CmdSetGroupFlag",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::fleet::CmdSetGroupLivery,
                "CmdSetGroupLivery",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdMoveOrder,
                "CmdMoveOrder",
                &[CommandFlag::Location],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdChangeTimetable,
                "CmdChangeTimetable",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdBulkChangeTimetable,
                "CmdBulkChangeTimetable",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdSetVehicleOnTime,
                "CmdSetVehicleOnTime",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdAutofillTimetable,
                "CmdAutofillTimetable",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::orders::CmdSetTimetableStart,
                "CmdSetTimetableStart",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::station_cmd::CmdOpenCloseAirport,
                "CmdOpenCloseAirport",
                &[],
                CommandType::RouteManagement
            ),
            (
                crate::objectives::CmdCreateLeagueTable<EncodedStr<'_>>,
                "CmdCreateLeagueTable",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdCreateLeagueTableElement<EncodedStr<'_>>,
                "CmdCreateLeagueTableElement",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdUpdateLeagueTableElementData<EncodedStr<'_>>,
                "CmdUpdateLeagueTableElementData",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdUpdateLeagueTableElementScore<EncodedStr<'_>>,
                "CmdUpdateLeagueTableElementScore",
                &[CommandFlag::Deity, CommandFlag::StrCtrl],
                CommandType::OtherManagement
            ),
            (
                crate::objectives::CmdRemoveLeagueTableElement,
                "CmdRemoveLeagueTableElement",
                &[CommandFlag::Deity],
                CommandType::OtherManagement
            ),
        ]
    };
}
#[cfg(test)]
pub(crate) use every_command;

/// Every command, in the order of `CMD_*`.
static ENTRIES: [Entry; Commands::CMD_END.to_underlying() as usize] = every_command!(entries);

const _: () = {
    let locations: [bool; Commands::CMD_END.to_underlying() as usize] = every_command!(locations);
    let mut index = 0;
    while index < ENTRIES.len() {
        assert!(ENTRIES[index].cmd.to_underlying() as usize == index);
        assert!(ENTRIES[index].flags.test(CommandFlag::Location) == locations[index]);
        index += 1;
    }
};

/// `IsValidCommand`: range-checks a `cmd`. Returns `true` if the command is valid.
pub(crate) const fn is_valid_command(cmd: Commands) -> bool {
    (cmd.to_underlying() as usize) < ENTRIES.len()
}

/// `GetCommandFlags`: returns the flags which belong to the given command.
pub(crate) fn get_command_flags(cmd: Commands) -> CommandFlags {
    native_assert!(is_valid_command(cmd));
    ENTRIES[usize::from(cmd.to_underlying())].flags
}

/// `GetCommandName`: returns the name which belongs to the given command.
pub(crate) fn get_command_name(cmd: Commands) -> &'static str {
    native_assert!(is_valid_command(cmd));
    ENTRIES[usize::from(cmd.to_underlying())].name
}

/// `GetCommandType`: the type of a command, read from the master command table.
pub(crate) fn get_command_type(cmd: Commands) -> CommandType {
    ENTRIES[usize::from(cmd.to_underlying())].r#type
}

/// The entry of `cmd`, which is valid.
pub(crate) fn entry(cmd: Commands) -> &'static Entry {
    &ENTRIES[usize::from(cmd.to_underlying())]
}
