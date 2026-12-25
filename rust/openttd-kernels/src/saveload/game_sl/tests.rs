//! Tests of the `GSDT` and `GSTR` chunks against expectations written from `game_sl.cpp`, through the
//! production codec over hand-built bytes. Each `GSDT` test holds the AI core's fixture, which owns
//! the company table; the scripts are
//! `script_config`'s test registry.

use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_STRING, FILE_U32, TestCodec, array, field, gamma,
};
use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
use super::{GSDT, GSTR};
use crate::ai::tests::Fixture;
use crate::game_text::{LanguageStrings, test_support::take_raw_strings};
use crate::openttd::GameMode;
use crate::script_config::ScriptSettingSource;
use crate::script_config::tests::{free, registry, settings_script};
use crate::script_info::{Info, ScriptInfoKind};

/// A saved string: its gamma length and bytes.
fn string(bytes: &[u8]) -> Vec<u8> {
    [gamma(bytes.len()), bytes.to_vec()].concat()
}

/// The header: `name`, `settings`, `version`.
fn header() -> Vec<u8> {
    [
        field(FILE_STRING, b"name"),
        field(FILE_STRING, b"settings"),
        field(FILE_U32, b"version"),
        vec![0],
    ]
    .concat()
}

/// A row: the script, then its saved data.
fn row(name: &[u8], version: u32, data: &[u8]) -> Vec<u8> {
    [
        string(name),
        string(b""),
        version.to_be_bytes().to_vec(),
        data.to_vec(),
    ]
    .concat()
}

/// A saved table holding the string `k`.
const DATA: [u8; 6] = [1, 0x03, 0x01, 1, b'k', 0xFF];

/// The current game's configuration: its info, version and whether it holds load data.
#[expect(unsafe_code, reason = "reads the slot's live record")]
fn config() -> (*mut Info, i32, bool) {
    let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_GAME);
    // SAFETY: The slot's live record, in a process with one test.
    unsafe {
        (
            (*config).info,
            (*config).version,
            !(*config).to_load_data.is_null(),
        )
    }
}

/// Run `test` in `mode` with the Game Script registry of `scripts`, then reset the slots
/// and free them.
fn with_scripts(mode: GameMode, scripts: &[*mut Info], test: impl FnOnce()) {
    let saved_mode = crate::session::game_mode();
    crate::session::set_game_mode(mode);
    let game = registry(ScriptInfoKind::GAME_INFO, scripts);
    test();
    crate::game_config::reset_all();
    free(game, scripts);
    crate::session::set_game_mode(saved_mode);
}

/// A second row is too many `GameScript` configs, in a game and in the menu.
#[test]
fn a_second_row_is_too_many_in_both_branches() {
    let _fixture = Fixture::new();
    for mode in [GameMode::GM_NORMAL, GameMode::GM_MENU] {
        let story = settings_script(1, ScriptInfoKind::GAME_INFO, b"Story", 1);
        with_scripts(mode, &[story], || {
            let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
            let one = row(b"Story", 1, &DATA);
            let loaded = codec.load(&GSDT, &array(CH_TABLE, Some(&header()), &[&one, &one]));
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, b"Too many GameScript configs");
        });
    }
}

/// A script that is no longer available leaves the configuration without one, and its data
/// is still read and dropped; the script that is available gets its data.
#[test]
fn a_missing_script_leaves_the_config_empty_and_reads_the_data() {
    let _fixture = Fixture::new();
    let story = settings_script(1, ScriptInfoKind::GAME_INFO, b"Story", 1);
    with_scripts(GameMode::GM_NORMAL, &[story], || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        crate::debug::tests::take();
        let loaded = codec.load(
            &GSDT,
            &array(CH_TABLE, Some(&header()), &[&row(b"Gone", 2, &DATA)]),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 0);
        assert_eq!(config(), (std::ptr::null_mut(), -1, false));
        let lines: Vec<_> = crate::debug::tests::take()
            .into_iter()
            .filter(|(category, ..)| category == "script")
            .map(|(_, _, line)| String::from_utf8(line).unwrap())
            .collect();
        assert_eq!(
            lines,
            [
                "The savegame has an GameScript by the name 'Gone', version 2 which is no longer available.",
                "This game will continue to run without GameScript.",
            ]
        );

        let loaded = codec.load(
            &GSDT,
            &array(CH_TABLE, Some(&header()), &[&row(b"Story", 1, &DATA)]),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(config(), (story, 1, true));
    });
}

/// Before `SLV_SAVELOAD_LIST_LENGTH` a row of `GSTR` counts its lines in `count`, and the list
/// has no length of its own; a control code in a line stays, and a line end becomes a space.
#[test]
fn an_old_row_counts_its_lines_in_a_field() {
    let codec = TestCodec::new(SaveLoadVersion(
        SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH.0 - 1,
    ));
    let row = |language: &[u8], lines: &[&[u8]]| {
        let count = u32::try_from(lines.len()).unwrap();
        let mut row = [string(language), count.to_be_bytes().to_vec()].concat();
        row.extend(lines.iter().flat_map(|line| string(line)));
        row
    };
    let english = row(b"english", &[b"GS_A :One", b"", "# \u{E000}\n".as_bytes()]);
    let german = row(b"german", &[b"GS_A :Eins"]);
    let loaded = codec.load(&GSTR, &array(CH_ARRAY, None, &[&english, &german]));
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let language = |language: &[u8], lines: &[&[u8]]| LanguageStrings {
        language: language.to_vec(),
        lines: lines.iter().map(|line| line.to_vec()).collect(),
    };
    assert_eq!(
        take_raw_strings(),
        [
            language(b"english", &[b"GS_A :One", b"", "# \u{E000} ".as_bytes()]),
            language(b"german", &[b"GS_A :Eins"]),
        ]
    );
}
