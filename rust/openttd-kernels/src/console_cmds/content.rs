/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The console command of the content service (`console_cmds.cpp`), which only a game with zlib
//! registers, and what the console says of the content client's events.

use super::help;
use crate::byte_strings::{
    format_array_as_hex, native_str_contains_ignore_case, native_str_equals_ignore_case,
};
use crate::console::{self, IConsoleCmdProc};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_COMMAND, CC_DEFAULT, CC_ERROR, CC_INFO, CC_WHITE};
use crate::debug::{Bytes, format};
use crate::gfx_type::TextColour;
use crate::md5::MD5_HASH_BYTES;
use crate::network_content as client;
use crate::tcp_content_type::{ContentID, ContentInfo, ContentInfoState, ContentType};
use std::sync::atomic::{AtomicBool, Ordering};

/// `StringToContentType`: resolve a string to a content type.
fn string_to_content_type(str: &[u8]) -> ContentType {
    const CONTENT_TYPES: [(&[u8], ContentType); 6] = [
        (b"base", ContentType::CONTENT_TYPE_BASE_GRAPHICS),
        (b"newgrf", ContentType::CONTENT_TYPE_NEWGRF),
        (b"ai", ContentType::CONTENT_TYPE_AI),
        (b"ailib", ContentType::CONTENT_TYPE_AI_LIBRARY),
        (b"scenario", ContentType::CONTENT_TYPE_SCENARIO),
        (b"heightmap", ContentType::CONTENT_TYPE_HEIGHTMAP),
    ];
    for (name, r#type) in CONTENT_TYPES {
        if native_str_equals_ignore_case(str, name) {
            return r#type;
        }
    }
    ContentType::CONTENT_TYPE_END
}

/// `ConsoleContentCallback::OnConnect`.
pub(crate) fn on_connect(success: bool) {
    iconsole_print!(
        CC_DEFAULT,
        "Content server connection {}.",
        if success { "established" } else { "failed" }
    );
}

/// `ConsoleContentCallback::OnDisconnect`.
pub(crate) fn on_disconnect() {
    iconsole_print(CC_DEFAULT, b"Content server connection closed.");
}

/// `ConsoleContentCallback::OnDownloadComplete`.
pub(crate) fn on_download_complete(cid: ContentID) {
    iconsole_print!(CC_DEFAULT, "Completed download of {}.", cid.base());
}

/// `OutputContentState`: the content state information that goes to the console, and its colour.
fn content_state(ci: &ContentInfo) -> (TextColour, Vec<u8>) {
    const TYPES: [&str;
        (ContentType::CONTENT_TYPE_END.to_underlying()
            - ContentType::CONTENT_TYPE_BEGIN.to_underlying()) as usize] = [
        "Base graphics",
        "NewGRF",
        "AI",
        "AI library",
        "Scenario",
        "Heightmap",
        "Base sound",
        "Base music",
        "Game script",
        "GS library",
    ];
    const STATES: [&str; 5] = [
        "Not selected",
        "Selected",
        "Dep Selected",
        "Installed",
        "Unknown",
    ];
    const STATE_TO_COLOUR: [TextColour; 5] = [CC_COMMAND, CC_INFO, CC_INFO, CC_WHITE, CC_ERROR];

    let state = usize::from(ci.state);
    let mut md5sum = [0; 2 * MD5_HASH_BYTES];
    format_array_as_hex(&ci.md5sum, &mut md5sum);
    let line = format(format_args!(
        "{}, {}, {}, {}, {:08X}, {}",
        ci.id,
        TYPES[usize::from(ci.r#type - ContentType::CONTENT_TYPE_BEGIN.to_underlying())],
        STATES[state],
        Bytes(&ci.name),
        ci.unique_id,
        Bytes(&md5sum)
    ));
    (STATE_TO_COLOUR[state], line)
}

/// Print the state of each record that `is_listed` takes, in their order. No record is borrowed
/// during a print, which can reach the network.
fn list_content(is_listed: impl Fn(&ContentInfo) -> bool) {
    iconsole_print(CC_WHITE, b"id, type, state, name");
    let mut index = 0;
    while let Some(state) = client::read_info(index, |ci| is_listed(ci).then(|| content_state(ci)))
    {
        index += 1;
        if let Some((colour, line)) = state {
            iconsole_print(colour, &line);
        }
    }
}

/// `ParseType<ContentID>`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`ParseInteger` gives a uint32_t"
)]
fn parse_content_id(arg: &[u8]) -> Option<ContentID> {
    crate::integer::parse_integer(arg, 10, 32, false).map(|id| ContentID::from_base(id as u32))
}

/// The part of `IConsoleStdLibRegister` for the content service.
pub(super) fn register() {
    /* Content downloading is only available with ZLIB */
    if cfg!(feature = "zlib") {
        console::cmd_register(b"content", IConsoleCmdProc::Rust(con_content), None);
    }
}

/// `ConContent`.
fn con_content(argv: &[&[u8]]) -> bool {
    /* The first content command of any form adds the console's callback. */
    static HAS_CALLBACK: AtomicBool = AtomicBool::new(false);
    if !HAS_CALLBACK.swap(true, Ordering::Relaxed) {
        client::add_console_callback();
    }

    let (action, arg) = match argv {
        [] | [_] => {
            return help(&[
                "Query, select and download content. Usage: 'content update|upgrade|select [id]|unselect [all|id]|state [filter]|download'.",
                "  update: get a new list of downloadable content; must be run first.",
                "  upgrade: select all items that are upgrades.",
                "  select: select a specific item given by its id. If no parameter is given, all selected content will be listed.",
                "  unselect: unselect a specific item given by its id or 'all' to unselect all.",
                "  state: show the download/select state of all downloadable content. Optionally give a filter string.",
                "  download: download all content you've selected.",
            ]);
        }
        &[_, action, ref rest @ ..] => (action, rest.first().copied()),
    };
    let is = |name: &[u8]| native_str_equals_ignore_case(action, name);

    if is(b"update") {
        client::request_content_list_type(
            arg.map_or(ContentType::CONTENT_TYPE_END, string_to_content_type),
        );
        return true;
    }

    if is(b"upgrade") {
        client::select_upgrade();
        return true;
    }

    if is(b"select") {
        select(arg);
        return true;
    }

    if is(b"unselect") {
        let Some(arg) = arg else {
            iconsole_print(CC_ERROR, b"You must enter the id.");
            return false;
        };
        if native_str_equals_ignore_case(arg, b"all") {
            client::unselect_all();
        } else if let Some(content_id) = parse_content_id(arg) {
            client::unselect(content_id);
        } else {
            iconsole_print(CC_ERROR, b"The given content-id is not a number or 'all'");
        }
        return true;
    }

    if is(b"state") {
        list_content(|ci| {
            arg.is_none_or(|filter| native_str_contains_ignore_case(&ci.name, filter))
        });
        return true;
    }

    if is(b"download") {
        let (mut files, mut bytes) = (0, 0);
        client::download_selected_content(&mut files, &mut bytes, false);
        iconsole_print!(
            CC_DEFAULT,
            "Downloading {} file(s) ({} bytes).",
            files,
            bytes
        );
        return true;
    }

    false
}

/// `content select [id]`.
fn select(arg: Option<&[u8]>) {
    let Some(arg) = arg else {
        /* List selected content */
        list_content(|ci| {
            matches!(
                ci.state(),
                ContentInfoState::Selected | ContentInfoState::Autoselected
            )
        });
        return;
    };
    if native_str_equals_ignore_case(arg, b"all") {
        /* The intention of this function was that you could download
         * everything after a filter was applied; but this never really
         * took off. Instead, a select few people used this functionality
         * to download every available package on BaNaNaS. This is not in
         * the spirit of this service. Additionally, these few people were
         * good for 70% of the consumed bandwidth of BaNaNaS. */
        iconsole_print(CC_ERROR, b"'select all' is no longer supported since 1.11.");
    } else if let Some(content_id) = parse_content_id(arg) {
        client::select(content_id);
    } else {
        iconsole_print(CC_ERROR, b"The given content-id is not a number or 'all'");
    }
}
