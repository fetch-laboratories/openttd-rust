/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The highscore table and `hs.dat`, against the statements of `highscore.cpp`. No scenario ends
//! a game or writes the file.

use super::*;
use crate::language::testing::{formatted, install_strings, numbers};
use crate::test_kit::{TestCompanies, TestDir};

/// Have `STR_HIGHSCORE_NAME` print its two parameters.
fn install_names() {
    install_strings(&[numbers(STR_HIGHSCORE_NAME, 2)]);
}

/// The name of company `id`, both of whose parameters are its index.
fn name(id: u64) -> Vec<u8> {
    formatted(STR_HIGHSCORE_NAME.base(), &[id, id])
}

/// The names and scores of `profile`'s table.
fn entries(profile: SettingsProfile) -> Vec<(Vec<u8>, u16)> {
    with_table(|table| {
        let table = &table[table_of(profile)];
        table.iter().map(|hs| (hs.name.clone(), hs.score)).collect()
    })
}

/// The scores of the custom table.
fn scores() -> Vec<u16> {
    let entries = entries(SettingsProfile::SP_CUSTOM);
    entries.into_iter().map(|(_, score)| score).collect()
}

/// A company's score goes in before the first that is not higher, an equal one included, moves
/// the others down and drops the last. Below the whole table it takes no place.
#[test]
#[expect(unsafe_code, reason = "sets the live company's performance")]
fn a_score_takes_its_place() {
    install_names();
    let mut companies = TestCompanies::new();
    let c = companies.add(CompanyID::from_base(4), |_| {});
    let save = |score: i32| {
        // SAFETY: The test's live company.
        unsafe { (*c.finances()).old_economy[0].performance_history = score };
        save_high_score_value(c)
    };

    for (score, place, expected) in [
        (500, 0, [500, 0, 0, 0, 0]),
        (900, 0, [900, 500, 0, 0, 0]),
        (700, 1, [900, 700, 500, 0, 0]),
        (600, 2, [900, 700, 600, 500, 0]),
        (100, 4, [900, 700, 600, 500, 100]),
        (99, -1, [900, 700, 600, 500, 100]),
        (700, 1, [900, 700, 700, 600, 500]),
    ] {
        assert_eq!(save(score), place, "{score}");
        assert_eq!(scores(), expected, "{score}");
    }

    let first = with_table(|table| {
        let hs = &table[table_of(SettingsProfile::SP_CUSTOM)][0];
        (hs.title, hs.score)
    });
    assert_eq!(first, (STR_HIGHSCORE_PERFORMANCE_TITLE_MOGUL, 900));
    assert_eq!(
        end_game_get_performance_title_from_value(1000),
        STR_HIGHSCORE_PERFORMANCE_TITLE_TYCOON_OF_THE_CENTURY
    );
    assert_eq!(
        end_game_get_performance_title_from_value(319),
        STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN
    );
}

/// A network game's table holds its companies by score, and the local company's place is
/// returned. A table of an earlier game leaves nothing behind.
#[test]
fn a_network_game_ranks_its_companies() {
    extern "C" fn local_company() -> u8 {
        6
    }
    install_names();
    let companies = TestCompanies::new().leak();
    for (id, score) in [(1, 300), (2, 800), (6, 500)] {
        companies.add(CompanyID::from_base(id), |c| {
            c.finances.old_economy[0].performance_history = score;
        });
    }
    crate::test_kit::set_company_identity(
        companies.identity(&crate::test_tables::COMPANY_IDENTITY),
    );
    let shared = Services {
        company_identity: crate::test_kit::company_identity,
        local_company,
        ..crate::test_tables::SHARED
    };
    let multiplayer = table_of(SettingsProfile::SP_MULTIPLAYER);
    with_table(|table| table[multiplayer][4].score = 9);

    assert_eq!(save_high_score_value_network_with(&shared), 1);
    let ranked = entries(SettingsProfile::SP_MULTIPLAYER);
    let none = (Vec::new(), 0);
    assert_eq!(
        ranked,
        [
            (name(2), 800),
            (name(6), 500),
            (name(1), 300),
            none.clone(),
            none
        ]
    );
    assert_eq!(scores(), [0; 5]);
}

/// The bytes of one entry of the file.
fn entry(name: &[u8], score: u16) -> Vec<u8> {
    let length = u8::try_from(name.len()).unwrap();
    [&[length][..], name, &score.to_ne_bytes(), b"  "].concat()
}

/// The file holds the four saved tables, a name cut to 255 bytes, and no multiplayer scores. A
/// load gives the names, scores and titles back.
#[test]
fn the_file_holds_the_saved_tables() {
    let dir = TestDir::new();
    let file = dir.name("hs.dat");
    set_highscore_file(file.clone());
    let set = |profile, place: usize, name: Vec<u8>, score| {
        with_table(|table| {
            table[table_of(profile)][place] = HighScore {
                name,
                title: StringID::INVALID_STRING_ID,
                score,
            };
        });
    };
    let custom = SettingsProfile::SP_CUSTOM;
    set(custom, 0, b"Ann, Transport".to_vec(), 640);
    set(custom, 1, vec![b'x'; 300], 0x0102);
    set(SettingsProfile::SP_MULTIPLAYER, 0, b"other".to_vec(), 9);
    save_to_high_score();

    let written = [
        entry(b"", 0).repeat(15),
        entry(b"Ann, Transport", 640),
        entry(&[b'x'; 255], 0x0102),
        entry(b"", 0).repeat(3),
    ]
    .concat();
    let path = dir.path().join("hs.dat");
    assert_eq!(std::fs::read(&path).unwrap(), written);

    load_from_high_score();
    let mut expected = vec![(Vec::new(), 0); 5];
    assert_eq!(entries(SettingsProfile::SP_MULTIPLAYER), expected);
    expected[0] = (b"Ann, Transport".to_vec(), 640);
    expected[1] = (vec![b'x'; 255], 0x0102);
    assert_eq!(entries(custom), expected);
    let title = with_table(|table| table[table_of(custom)][0].title);
    assert_eq!(title, STR_HIGHSCORE_PERFORMANCE_TITLE_CAPITALIST);
}

/// A file cut short keeps the rows before the cut. Cut within a name or before the score, the
/// row stays empty; within the score, its first byte is in the table without a name; before the
/// two spaces, the row is whole, as seeking past the end is no error.
#[test]
fn a_cut_file_keeps_what_it_held() {
    let dir = TestDir::new();
    let empty = || (Vec::new(), 0);
    let first = entry(b"one", 0x0304);
    let last = entry(b"two", 0x0506);
    let low = u16::from_ne_bytes([0x0506_u16.to_ne_bytes()[0], 0]);
    // The first of the saved tables is that of `SP_EASY`, the lowest place.
    let rows = || {
        with_table(|table| {
            let rows = table[0].iter();
            rows.map(|hs| (hs.name.clone(), hs.score))
                .collect::<Vec<_>>()
        })
    };
    for (cut, row) in [
        (0, empty()),
        (2, empty()),
        (4, empty()),
        (5, (Vec::new(), low)),
        (6, (b"two".to_vec(), 0x0506)),
        (7, (b"two".to_vec(), 0x0506)),
    ] {
        let contents = [&*first, &last[..cut]].concat();
        set_highscore_file(dir.write("hs.dat", &contents));
        load_from_high_score();
        assert_eq!(rows()[0], (b"one".to_vec(), 0x0304), "{cut}");
        assert_eq!(rows()[1], row, "{cut}");
        assert_eq!(rows()[2..], [empty(), empty(), empty()], "{cut}");
    }

    set_highscore_file(dir.name("missing.dat"));
    load_from_high_score();
    assert_eq!(rows(), vec![empty(); 5]);
}
