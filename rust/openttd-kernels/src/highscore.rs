/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `highscore.h` and `highscore.cpp`: declaration and definition of functions used for highscore
//! handling. The windows that show the scores are C++.
//!
//! The table and the file name are process-wide statics serialised by the game-state mutex, or
//! alone at startup and shutdown. No reference to the table spans a call out of this module.

use crate::company::CompanyRef;
use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::game_state::GameState;
use crate::raw_field::read_field;
use crate::services::{ByteSpan, Services};
use crate::settings_type::SettingsProfile;
use crate::stdio::{FileHandle, SEEK_CUR};
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_HIGHSCORE_NAME, STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_CAPITALIST, STR_HIGHSCORE_PERFORMANCE_TITLE_ENTREPRENEUR,
    STR_HIGHSCORE_PERFORMANCE_TITLE_INDUSTRIALIST, STR_HIGHSCORE_PERFORMANCE_TITLE_MAGNATE,
    STR_HIGHSCORE_PERFORMANCE_TITLE_MOGUL, STR_HIGHSCORE_PERFORMANCE_TITLE_TYCOON_OF_THE_CENTURY,
};
use openttd_core::string_validation::str_make_valid;

/// `HighScore`.
struct HighScore {
    /// The name of the company and president.
    name: Vec<u8>,
    /// NOSAVE, has troubles with changing string-numbers.
    title: StringID,
    /// The score for this high score. Do NOT change type, will break hs.dat
    score: u16,
}
impl HighScore {
    /// `HighScore{}`.
    const NONE: Self = Self {
        name: Vec::new(),
        title: StringID::INVALID_STRING_ID,
        score: 0,
    };
}

/// `HighScores`: record 5 high scores.
type HighScores = [HighScore; 5];
/// `HighScoresTable`: record high score for each of the difficulty levels.
type HighScoresTable = [HighScores; SettingsProfile::SP_HIGHSCORE_END.to_underlying() as usize];

/// `HighScoresTable{}`.
const NO_HIGH_SCORES: HighScoresTable =
    [const { [HighScore::NONE; 5] }; SettingsProfile::SP_HIGHSCORE_END.to_underlying() as usize];

/// `_highscore_table`: table with all the high scores.
static HIGHSCORE_TABLE: GameState<HighScoresTable> = GameState::new(NO_HIGH_SCORES);
/// `_highscore_file`: the file to store the highscore data in.
static HIGHSCORE_FILE: GameState<Vec<u8>> = GameState::new(Vec::new());

/// Runs `f`, which calls nothing that reaches the table, on `_highscore_table`.
#[expect(unsafe_code, reason = "borrows the serialised table for the call")]
fn with_table<R>(f: impl FnOnce(&mut HighScoresTable) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `f`.
    f(unsafe { &mut *HIGHSCORE_TABLE.get() })
}

/// `_highscore_table[profile]`'s place.
fn table_of(profile: SettingsProfile) -> usize {
    usize::from(profile.to_underlying())
}

/// `_highscore_file`.
#[expect(unsafe_code, reason = "copies the serialised file name")]
fn highscore_file() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*HIGHSCORE_FILE.get() }.clone()
}
/// `_highscore_file = file`.
#[expect(unsafe_code, reason = "stores the serialised file name")]
pub(crate) fn set_highscore_file(file: Vec<u8>) {
    // SAFETY: The module's contract; one store.
    unsafe { *HIGHSCORE_FILE.get() = file };
}

/// `_endgame_perf_titles`.
static ENDGAME_PERF_TITLES: [StringID; 16] = [
    STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_BUSINESSMAN,
    STR_HIGHSCORE_PERFORMANCE_TITLE_ENTREPRENEUR,
    STR_HIGHSCORE_PERFORMANCE_TITLE_ENTREPRENEUR,
    STR_HIGHSCORE_PERFORMANCE_TITLE_INDUSTRIALIST,
    STR_HIGHSCORE_PERFORMANCE_TITLE_INDUSTRIALIST,
    STR_HIGHSCORE_PERFORMANCE_TITLE_CAPITALIST,
    STR_HIGHSCORE_PERFORMANCE_TITLE_CAPITALIST,
    STR_HIGHSCORE_PERFORMANCE_TITLE_MAGNATE,
    STR_HIGHSCORE_PERFORMANCE_TITLE_MAGNATE,
    STR_HIGHSCORE_PERFORMANCE_TITLE_MOGUL,
    STR_HIGHSCORE_PERFORMANCE_TITLE_MOGUL,
    STR_HIGHSCORE_PERFORMANCE_TITLE_TYCOON_OF_THE_CENTURY,
];

/// `EndGameGetPerformanceTitleFromValue`.
fn end_game_get_performance_title_from_value(value: u32) -> StringID {
    let value = (value / 64).min(ENDGAME_PERF_TITLES.len() as u32 - 1);

    ENDGAME_PERF_TITLES[value as usize]
}

/// `c->old_economy[0].performance_history`.
#[expect(unsafe_code, reason = "a load from the live company")]
fn performance_history(c: CompanyRef) -> i32 {
    read_field!(c.finances(), old_economy[0].performance_history)
}

/// `highscore.score = c->old_economy[0].performance_history`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original stores the int32_t performance_history in a uint16_t (highscore.cpp)"
)]
fn score_of(c: CompanyRef) -> u16 {
    performance_history(c) as u16
}

/// The entry of company `c`: its manager and company name string, score and title.
fn high_score_of(c: CompanyRef) -> HighScore {
    let index = Integer(u64::from(c.index().base()));
    let name = get_string(STR_HIGHSCORE_NAME, [index, index]); // get manager/company name string
    let score = score_of(c);
    HighScore {
        name,
        title: end_game_get_performance_title_from_value(u32::from(score)),
        score,
    }
}

/// `SaveHighScoreValue`: save the highscore for the company. It returns the index the company
/// got in the high score table, or -1 when it did not end up in the table.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original returns std::distance as int8_t (highscore.cpp SaveHighScoreValue)"
)]
fn save_high_score_value(c: CompanyRef) -> i8 {
    let custom = table_of(SettingsProfile::SP_CUSTOM);
    let score = score_of(c);

    let place = with_table(|table| table[custom].iter().position(|hs| hs.score <= score));

    // If we cannot find it, our score is not high enough.
    let Some(place) = place else {
        return -1;
    };

    let entry = high_score_of(c);
    with_table(|table| {
        // Move all elements one down starting from the replaced one
        table[custom][place..].rotate_right(1);

        // Fill the elements.
        table[custom][place] = entry;
    });
    place as i8
}

/// `SaveHighScoreValueNetwork`: save the highscores in a network game when it has ended. It
/// returns the position of the local company in the highscore list.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "static_cast<int8_t>(i) (highscore.cpp SaveHighScoreValueNetwork)"
)]
fn save_high_score_value_network(shared: &Services) -> i8 {
    let mut local_company_place = -1;

    // Sort all active companies with the highest score first
    let mut cl: Vec<_> = CompanyRef::iterate(shared).collect();

    // `HighScoreSorter`: sort all companies given their performance
    crate::std_sort::sort(&mut cl, |&a, &b| {
        performance_history(b) < performance_history(a)
    });

    // Clear the high scores from the previous network game.
    let multiplayer = table_of(SettingsProfile::SP_MULTIPLAYER);
    with_table(|table| table[multiplayer] = [HighScore::NONE; 5]);

    for (i, &c) in cl.iter().take(5).enumerate() {
        let entry = high_score_of(c);
        with_table(|table| table[multiplayer][i] = entry);

        if c.index() == CompanyID::from_base((shared.local_company)()) {
            local_company_place = i as i8;
        }
    }

    local_company_place
}

/// `SaveToHighScore`: save `HighScore` table to file.
fn save_to_high_score() {
    let Some(mut fp) = FileHandle::open(&highscore_file(), b"wb") else {
        return;
    };

    let saved = with_table(|table| {
        // Does not iterate through the complete array!.
        table[..table_of(SettingsProfile::SP_SAVED_HIGHSCORE_END)]
            .iter()
            .flatten()
            .all(|hs| {
                // This code is weird and old fashioned to keep compatibility with the old high
                // score files.
                let name_length = u8::try_from(hs.name.len()).unwrap_or(u8::MAX);
                // Write the string length of the name
                if fp.write(&[name_length]) != 1 {
                    return false;
                }
                // Yes... could be 0 bytes too
                fp.write(&hs.name[..usize::from(name_length)]);
                // The two spaces used to be hs.title, not saved anymore; compatibility
                fp.write(&hs.score.to_ne_bytes()) == 2 && fp.write(b"  ") == 2
            })
    });
    if !saved {
        debug!(misc, 1, "Could not save highscore.");
    }
}

/// `LoadFromHighScore`: initialize the highscore table to 0 and if any file exists, load in
/// values.
fn load_from_high_score() {
    with_table(|table| *table = NO_HIGH_SCORES);

    let Some(mut fp) = FileHandle::open(&highscore_file(), b"rb") else {
        return;
    };

    let loaded = with_table(|table| {
        // Does not iterate through the complete array!.
        table[..table_of(SettingsProfile::SP_SAVED_HIGHSCORE_END)]
            .iter_mut()
            .flatten()
            .all(|hs| load_high_score(&mut fp, hs))
    });
    if !loaded {
        debug!(misc, 1, "Highscore corrupted");
    }
}

/// Load one entry of the file into `hs`: whether the file held it. This code is weird and old
/// fashioned to keep compatibility with the old high score files.
fn load_high_score(fp: &mut FileHandle, hs: &mut HighScore) -> bool {
    let mut name_length = [0];
    if fp.read(&mut name_length) != 1 {
        return false;
    }
    let mut buffer = [0; u8::MAX as usize];
    let name = &mut buffer[..usize::from(name_length[0])];
    // Yes... could be 0 bytes too. A name cut short is not noticed here: the score is then
    // missing.
    fp.read(name);

    // A score cut short leaves its first byte in the table.
    let mut score = hs.score.to_ne_bytes();
    let read = fp.read(&mut score);
    hs.score = u16::from_ne_bytes(score);
    // Used to be hs.title, not saved anymore; compatibility
    if read != score.len() || fp.seek(2, SEEK_CUR) == -1 {
        return false;
    }

    hs.name = str_make_valid(name);
    hs.title = end_game_get_performance_title_from_value(u32::from(hs.score));
    true
}

crate::abi::shared_records! {
    fn abi_record;
    /// One entry of the table for the window that shows it.
    "OpenTTDHighScore" ["highscore"] => pub struct HighScoreView {
        /// `HighScore::name`, borrowed until the table next changes.
        pub name: ByteSpan => "OpenTTDByteSpan",
        /// `HighScore::title`.
        pub title: u32,
        /// `HighScore::score`.
        pub score: u16,
    }
}

/// `_highscore_table[difficulty][rank]`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_get(difficulty: usize, rank: usize) -> HighScoreView {
    with_table(|table| {
        let hs = &table[difficulty][rank];
        HighScoreView {
            name: ByteSpan::of(&hs.name),
            title: hs.title.base(),
            score: hs.score,
        }
    })
}
/// `LoadFromHighScore`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_load() {
    load_from_high_score();
}
/// `EndGameGetPerformanceTitleFromValue`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_performance_title(value: u32) -> u32 {
    end_game_get_performance_title_from_value(value).base()
}
/// `SaveToHighScore`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_save() {
    save_to_high_score();
}
/// `SaveHighScoreValue`, for the live company `c`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_save_value(c: CompanyRef) -> i8 {
    save_high_score_value(c)
}
/// `SaveHighScoreValueNetwork`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_highscore_save_value_network(shared: &Services) -> i8 {
    save_high_score_value_network(shared)
}

#[cfg(test)]
mod tests;
