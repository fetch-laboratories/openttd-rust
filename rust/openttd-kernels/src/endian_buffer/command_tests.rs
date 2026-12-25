/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Every command's arguments and results against the pinned original's traits.

use super::{EndianBufferReader, EndianBufferWriter, UnpackCommand, UnpackTuple, packed};
use crate::command_type::Commands;
use crate::oracle;
use crate::strings_type::EncodedStr;
use crate::tile_type::TileIndex;
use std::collections::HashMap;
use std::fmt::Write as _;

/// What the oracle observes of one command.
struct Observed {
    /// The command.
    cmd: Commands,
    /// The struct's type.
    r#type: &'static str,
    /// The oracle's `command` row.
    traits: fn() -> String,
    /// The most bytes the arguments pack to.
    max_size: Option<usize>,
    /// The bytes of the arguments read from a buffer, and the tile of the command's message.
    arguments: fn(&[u8]) -> (Vec<u8>, TileIndex),
    /// The bytes of the results read from a buffer.
    results: fn(&[u8]) -> Vec<u8>,
    /// The client IDs of the arguments read from a buffer.
    client_ids: fn(&[u8]) -> ClientIds,
}

/// What `SetClientIds` does to one command's arguments.
#[derive(Debug, PartialEq, Eq)]
struct ClientIds {
    /// `AllClientIdsSet` before it.
    set_before: bool,
    /// `AllClientIdsSet` after it.
    set_after: bool,
    /// The arguments' bytes after it.
    bytes: Vec<u8>,
}

/// The arguments read from `buffer`.
fn unpack<'a, C: UnpackCommand<'a>>(buffer: &'a [u8]) -> C {
    C::unpack(&mut EndianBufferReader::new(buffer))
}

/// The oracle's name of a struct or a field, from its tokens.
fn name(tokens: &'static str) -> &'static str {
    tokens
        .split_once('<')
        .map_or(tokens, |(name, _)| name)
        .trim_start_matches("r#")
}

fn traits<'a, C: UnpackCommand<'a>>() -> String {
    let mut row = format!("{} {}", name(C::NAME), u8::from(C::LOCATION));
    for (field, r#type) in C::FIELDS.iter().zip(unpack::<C>(&[]).types()) {
        let _ = write!(row, " {}:{type}", name(field));
    }
    row += " ->";
    for r#type in C::Results::TYPES {
        let _ = write!(row, " {type}");
    }
    row
}

fn results<'a, C: UnpackCommand<'a>>(buffer: &'a [u8]) -> Vec<u8> {
    EndianBufferWriter::from_value(|w| C::Results::repack(&mut EndianBufferReader::new(buffer), w))
}

/// Each argument struct, observed.
macro_rules! commands {
    ($($args:ty,)+) => {
        [$(Observed {
            cmd: <$args as super::PackCommand>::CMD,
            r#type: <$args as UnpackCommand<'_>>::NAME,
            traits: traits::<$args>,
            max_size: <$args as super::PackCommand>::MAX_SIZE,
            arguments: |buffer| {
                let args = unpack::<$args>(buffer);
                (packed(&args), super::PackCommand::tile(&args))
            },
            results: |buffer| results::<$args>(buffer),
            client_ids: |buffer| {
                let mut args = unpack::<$args>(buffer);
                let set_before = super::PackCommand::all_client_ids_set(&args);
                super::PackCommand::set_client_ids(&mut args);
                ClientIds {
                    set_before,
                    set_after: super::PackCommand::all_client_ids_set(&args),
                    bytes: packed(&args),
                }
            },
        }),+]
    };
}

/// Every command, in the order of `CMD_*`.
static COMMANDS: [Observed; 145] = commands![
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
];

/// The bytes a hexadecimal field of the oracle stands for.
fn bytes(field: &str) -> Vec<u8> {
    let digits = field.trim_matches('-');
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_owned();
    }
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// All 145 commands have the original's parameters and results, by name, type and order, and
/// read and write their bytes as `EndianBufferReader` and `EndianBufferWriter` do: each
/// value, each alternative of a variant and an unknown one, and a buffer that ends early.
#[test]
fn every_command_has_the_original_arguments_and_results() {
    let sections = oracle::parse(include_str!("command-arguments-oracle.txt"));
    for (index, command) in COMMANDS.iter().enumerate() {
        assert_eq!(usize::from(command.cmd.to_underlying()), index);
    }
    oracle::check(
        &sections,
        "command",
        COMMANDS
            .iter()
            .map(|c| (name(c.r#type).to_owned(), (c.traits)())),
    );

    let by_name: HashMap<_, _> = COMMANDS.iter().map(|c| (name(c.r#type), c)).collect();
    assert_eq!(by_name.len(), COMMANDS.len());
    for (section, is_arguments) in [("arguments", true), ("results", false)] {
        let rows = &sections[section];
        oracle::check(
            &sections,
            section,
            (0..rows.len()).map(|case| {
                let row: Vec<_> = rows.case(case).unwrap().split(' ').collect();
                let (command, buffer) = (by_name[row[0]], bytes(row[1]));
                let written = if is_arguments {
                    let (written, tile) = (command.arguments)(&buffer);
                    assert!(command.max_size.is_none_or(|size| size == written.len()));
                    /* The message's place is the first argument alone, if it is a tile. */
                    let traits = (command.traits)();
                    let first = traits.split(' ').nth(2).unwrap();
                    let expected = if first.ends_with(":TileIndex") {
                        u32::from_le_bytes(written[..4].try_into().unwrap())
                    } else {
                        0
                    };
                    assert_eq!(tile.base(), expected, "{}", row[0]);
                    written
                } else {
                    (command.results)(&buffer)
                };
                let got = format!("{} {} {}", row[0], row[1], hex(&written));
                (row[0].to_owned(), got)
            }),
        );
    }
}

/// `AllClientIdsSet` sees the unset `ClientID` of each of the four commands that have one.
/// `SetClientIds` makes it the server's, and changes no other argument and no set ID.
#[test]
fn client_ids_are_set_in_the_commands_that_have_one() {
    let mut with_client = 0;
    for command in &COMMANDS {
        let name = command.r#type;
        let has_client = (command.traits)().contains(":ClientID");
        with_client += usize::from(has_client);

        /* `INVALID_CLIENT_ID` is 0 and `CLIENT_ID_SERVER` 1. */
        let ids = (command.client_ids)(&[]);
        assert_eq!(
            (ids.set_before, ids.set_after),
            (!has_client, true),
            "{name}"
        );
        let changed: Vec<_> = ids.bytes.into_iter().filter(|&byte| byte != 0).collect();
        assert_eq!(changed, vec![1; usize::from(has_client)], "{name}");

        let (bytes, _) = (command.arguments)(&[2; 32]);
        let unchanged = ClientIds {
            set_before: true,
            set_after: true,
            bytes,
        };
        assert_eq!((command.client_ids)(&[2; 32]), unchanged, "{name}");
    }
    assert_eq!(with_client, 4);
}
