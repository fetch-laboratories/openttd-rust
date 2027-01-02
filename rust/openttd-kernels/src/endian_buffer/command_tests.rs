/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Every command's arguments and results against the pinned original's traits.

use super::{CommandResults, EndianBufferReader, EndianBufferWriter, UnpackCommand, packed};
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
    for (field, r#type) in C::FIELDS.iter().zip(C::TYPES) {
        let _ = write!(row, " {}:{type}", name(field));
    }
    row += " ->";
    for r#type in C::Results::TYPES {
        let _ = write!(row, " {type}");
    }
    row
}

fn results<'a, C: UnpackCommand<'a>>(buffer: &'a [u8]) -> Vec<u8> {
    EndianBufferWriter::from_value(|w| {
        C::Results::read(&mut EndianBufferReader::new(buffer)).write(w);
    })
}

/// Each argument struct, observed.
macro_rules! commands {
    ($(($args:ty, $_name:literal, $_flags:expr, $_type:expr),)+) => {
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
                super::PackCommand::edit_client_ids(&mut args, &super::set_client_id);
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
static COMMANDS: [Observed; 145] = crate::command_table::every_command!(commands);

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
    oracle::check(
        &sections,
        "traits",
        (0..Commands::CMD_END.to_underlying()).map(|raw| {
            let cmd = Commands::from_underlying(raw);
            let got = format!(
                "{} {} {}",
                crate::command_table::get_command_name(cmd),
                crate::command_table::get_command_flags(cmd).base(),
                crate::command_table::get_command_type(cmd).to_underlying(),
            );
            (format!("command {raw}"), got)
        }),
    );
    for raw in 0..=u8::MAX {
        let cmd = Commands::from_underlying(raw);
        assert_eq!(
            crate::command_table::is_valid_command(cmd),
            raw < Commands::CMD_END.to_underlying(),
            "command {raw}"
        );
    }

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
