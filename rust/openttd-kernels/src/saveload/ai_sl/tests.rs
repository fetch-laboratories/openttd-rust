//! Tests of the `AIPL` chunk against expectations written from `ai_sl.cpp`, through the
//! production codec over hand-built bytes. Each test holds the AI core's fixture, which owns
//! the process-wide lock, then the codec's; the scripts are `script_config`'s test registry.

use super::super::test_codec::{CH_SPARSE_TABLE, FILE_I8, FILE_STRING, FILE_U32, TestCodec};
use super::super::test_codec::{array, field, gamma};
use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
use super::AIPL;
use crate::ai::tests::{Fixture, company};
use crate::company_type::CompanyID;
use crate::openttd::GameMode;
use crate::script_config::ScriptSettingSource;
use crate::script_config::tests::{free, registry, settings_script};
use crate::script_info::{Info, ScriptInfoKind};

/// A saved string: its gamma length and bytes.
fn string(bytes: &[u8]) -> Vec<u8> {
    [gamma(bytes.len()), bytes.to_vec()].concat()
}

/// The header of a file of `SLV_AI_LOCAL_CONFIG` or later: `name`, `settings`, `version`.
fn header() -> Vec<u8> {
    [
        field(FILE_STRING, b"name"),
        field(FILE_STRING, b"settings"),
        field(FILE_U32, b"version"),
        vec![0],
    ]
    .concat()
}

/// The row of company `index`: its configured script, then the given running part.
fn row(index: usize, name: &[u8], version: u32, running: &[u8]) -> Vec<u8> {
    [
        gamma(index),
        string(name),
        string(b""),
        version.to_be_bytes().to_vec(),
        running.to_vec(),
    ]
    .concat()
}

/// The running part of a row: the running script, then its saved data.
fn running(name: &[u8], version: u32, data: &[u8]) -> Vec<u8> {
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

/// The current game's configuration of `company`: its info, version and whether it holds
/// load data.
#[expect(unsafe_code, reason = "reads the slot's live record")]
fn game_config(company: u8) -> (*mut Info, i32) {
    let config = crate::ai_config::get_config(
        CompanyID::from_base(company),
        ScriptSettingSource::SSS_FORCE_GAME,
    );
    // SAFETY: The slot's live record, under the fixture's lock.
    unsafe { ((*config).info, (*config).version) }
}

/// A loaded item's type byte and value.
type Item = (u8, i64);

/// The running configuration of `company`: its info, version and load data's types and
/// values, or `None`.
#[expect(unsafe_code, reason = "reads the slot's live record")]
fn running_config(company: u8) -> Option<(*mut Info, i32, Option<Vec<Item>>)> {
    let config = crate::ai_config::running(CompanyID::from_base(company));
    if config.is_null() {
        return None;
    }
    // SAFETY: The slot's live record, under the fixture's lock; the list is the record's.
    unsafe {
        let data = (*config).to_load_data;
        let values = (!data.is_null()).then(|| {
            (*data)
                .items
                .iter()
                .map(|i| (i.kind.base(), i.value))
                .collect()
        });
        Some(((*config).info, (*config).version, values))
    }
}

/// The `script` lines logged since the last take.
fn script_lines() -> Vec<String> {
    crate::debug::tests::take()
        .into_iter()
        .filter(|(category, level, _)| category == "script" && *level == 0)
        .map(|(_, _, line)| String::from_utf8(line).unwrap())
        .collect()
}

/// Run `test` in `mode` with the AI registry of `scripts`, then reset the slots and free them.
fn with_scripts(mode: GameMode, scripts: &[*mut Info], test: impl FnOnce()) {
    let saved_mode = crate::session::game_mode();
    crate::session::set_game_mode(mode);
    let ai = registry(ScriptInfoKind::AI_INFO, scripts);
    test();
    crate::ai_config::reset_all();
    let mut c = CompanyID::Begin;
    while c < crate::company_type::MAX_COMPANIES {
        crate::ai::openttd_rust_ai_release(c);
        c.increment();
    }
    free(ai, scripts);
    crate::session::set_game_mode(saved_mode);
}

/// A row index at or past `MAX_COMPANIES` is too many AI configs; one whose low byte is
/// `0xFF` ends the loop with the row unread, so the chunk is corrupt; one of 256 lands on
/// company 0.
#[test]
fn row_indices_narrow_to_the_company_byte() {
    let _fixture = Fixture::new();
    let here = settings_script(1, ScriptInfoKind::AI_INFO, b"Here", 1);
    with_scripts(GameMode::GM_NORMAL, &[here], || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let load =
            |rows: &[&[u8]]| codec.load(&AIPL, &array(CH_SPARSE_TABLE, Some(&header()), rows));

        let loaded = load(&[&row(15, b"Here", 1, &[])]);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many AI configs");

        let loaded = load(&[&row(255, b"Here", 1, &[])]);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Invalid array length");
        assert!(game_config(0).0.is_null(), "the row was not read");

        let loaded = load(&[&row(256, b"Here", 1, &[])]);
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(game_config(0), (here, 1));
    });
}

/// Before `SLV_AI_LOCAL_CONFIG` a row with `is_random` set configures a random AI, whatever
/// its name; one without configures the named script.
#[test]
fn a_random_row_before_local_config_gives_the_random_ai() {
    let _fixture = Fixture::new();
    let here = settings_script(1, ScriptInfoKind::AI_INFO, b"Here", 1);
    with_scripts(GameMode::GM_NORMAL, &[here], || {
        let codec = TestCodec::new(SaveLoadVersion(300));
        let header = [
            field(FILE_STRING, b"name"),
            field(FILE_STRING, b"settings"),
            field(FILE_U32, b"version"),
            field(FILE_I8, b"is_random"),
            vec![0],
        ]
        .concat();
        let loaded = codec.load(
            &AIPL,
            &array(
                CH_SPARSE_TABLE,
                Some(&header),
                &[&row(0, b"Here", 1, &[1]), &row(1, b"Here", 1, &[0])],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(game_config(0), (std::ptr::null_mut(), -1), "random");
        assert_eq!(game_config(1), (here, 1));
    });
}

/// A running AI whose saved version its only script can no longer load takes the latest
/// version: the stream is read to the row's end and the configuration gets no data. A
/// version the script can load keeps the data, after the version.
#[test]
#[expect(
    unsafe_code,
    reason = "sets the test record's minimum loadable version"
)]
fn a_running_ai_the_script_cannot_load_takes_the_latest_without_data() {
    let _fixture = Fixture::new();
    let old = settings_script(1, ScriptInfoKind::AI_INFO, b"Old", 5);
    // SAFETY: The test's live record.
    unsafe { (*old).min_loadable_version = 3 };
    with_scripts(GameMode::GM_NORMAL, &[old], || {
        company(2, true);
        company(3, true);
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = codec.load(
            &AIPL,
            &array(
                CH_SPARSE_TABLE,
                Some(&header()),
                &[
                    &row(2, b"Old", 2, &running(b"Old", 2, &DATA)),
                    &row(3, b"Old", 4, &running(b"Old", 4, &DATA)),
                ],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 0);
        assert_eq!(running_config(2), Some((old, 5, None)));
        assert_eq!(
            running_config(3),
            Some((
                old,
                5,
                Some(vec![(0x00, 4), (0x03, 0), (0x01, 0), (0xFF, 0)])
            )),
            "the version, the table, its string and its end"
        );
        let unavailable =
            "The savegame has an AI by the name 'Old', version 2 which is no longer available.";
        assert_eq!(
            script_lines(),
            [
                unavailable,
                "The latest version of that AI has been configured instead",
                unavailable,
                "The latest version of that AI has been loaded instead, but it'll not get the savegame data as it's incompatible.",
            ]
        );
    });
}

/// In the menu a valid AI's running row is read and dropped, and nothing is configured.
#[test]
fn the_menu_reads_the_running_row_and_keeps_nothing() {
    let _fixture = Fixture::new();
    let here = settings_script(1, ScriptInfoKind::AI_INFO, b"Here", 1);
    with_scripts(GameMode::GM_MENU, &[here], || {
        company(2, true);
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = codec.load(
            &AIPL,
            &array(
                CH_SPARSE_TABLE,
                Some(&header()),
                &[&row(2, b"Here", 1, &running(b"Here", 1, &DATA))],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 0);
        assert_eq!(game_config(2), (std::ptr::null_mut(), -1));
        assert_eq!(running_config(2), None);
    });
}
