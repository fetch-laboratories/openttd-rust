/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure table and memory/borrow-safety unit tests for the news queue.

use super::*;
use crate::news_type::NewsFlags;
use crate::session::set_game_mode;
use crate::settings::get_setting_from_name;
use crate::strings_func::get_encoded_string;

fn setup_normal_game() {
    set_game_mode(GameMode::GM_NORMAL);
    settings_client().sound.news_full.set(false);
    settings_client().sound.news_ticker.set(false);
    init_news_item_structs();
}

fn add_item(r#type: NewsType, style: NewsStyle, ref1: NewsReference) -> NewsId {
    add_news_item(AddNewsItemArgs {
        ref1,
        ..AddNewsItemArgs::new(
            get_encoded_string(StringID::from_base(1), &[]),
            r#type,
            style,
            NewsFlags::default(),
        )
    });
    news_id_at(0).expect("item inserted at front")
}

const EXPECTED_NEWS_TYPE_DATA: [(NewsType, &[u8], u8, SoundFx); 16] = [
    (
        NewsType::ArrivalCompany,
        b"news_display.arrival_player",
        60,
        SoundFx::SND_1D_APPLAUSE,
    ),
    (
        NewsType::ArrivalOther,
        b"news_display.arrival_other",
        60,
        SoundFx::SND_1D_APPLAUSE,
    ),
    (
        NewsType::Accident,
        b"news_display.accident",
        90,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::AccidentOther,
        b"news_display.accident_other",
        90,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::CompanyInfo,
        b"news_display.company_info",
        60,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::IndustryOpen,
        b"news_display.open",
        90,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::IndustryClose,
        b"news_display.close",
        90,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::Economy,
        b"news_display.economy",
        30,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::IndustryCompany,
        b"news_display.production_player",
        30,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::IndustryOther,
        b"news_display.production_other",
        30,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::IndustryNobody,
        b"news_display.production_nobody",
        30,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::Advice,
        b"news_display.advice",
        150,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::NewVehicles,
        b"news_display.new_vehicles",
        30,
        SoundFx::SND_1E_NEW_ENGINE,
    ),
    (
        NewsType::Acceptance,
        b"news_display.acceptance",
        90,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::Subsidies,
        b"news_display.subsidies",
        180,
        SoundFx::SND_BEGIN,
    ),
    (
        NewsType::General,
        b"news_display.general",
        60,
        SoundFx::SND_BEGIN,
    ),
];

/// Every row of `NEWS_TYPE_DATA` matches the original setting name, age and sound, and resolves
/// via `get_setting_from_name`.
#[test]
fn news_type_table_matches_original_and_resolves_settings() {
    for (r#type, name, age, sound) in EXPECTED_NEWS_TYPE_DATA {
        let row = news_type_data(r#type);
        assert_eq!(row.name, name);
        assert_eq!(row.age, age);
        assert_eq!(row.sound, sound);
        assert!(
            get_setting_from_name(row.name).is_some_and(|sd| sd.int().is_some()),
            "setting {:?} missing",
            String::from_utf8_lossy(row.name)
        );
    }
}

/// Safe public news readers enforce borrow safety via `RefCell`: a callback that tries to
/// re-enter a queue writer panics rather than creating aliasing `&mut NewsQueue`.
#[test]
fn reentrant_write_inside_reader_callback_panics() {
    setup_normal_game();
    let id = add_item(NewsType::General, NewsStyle::Normal, NewsReference::None);
    let outcome = std::panic::catch_unwind(|| {
        let _ = with_news_item(id, |_| {
            set_news_duration(42);
        });
    });
    assert!(outcome.is_err());
    // Queue remains usable after the caught reentrant panic.
    set_news_duration(7);
    assert_eq!(with_news(|q| q.duration), 7);
}

/// A lock-free survey reader holds an immutable snapshot while concurrent queue mutations
/// publish newer snapshots; retired snapshots stay alive until the reader finishes and are
/// reclaimed on the next publication.
#[test]
fn survey_snapshot_stays_valid_while_queue_mutates_and_reclaims_after() {
    setup_normal_game();
    let id = add_item(NewsType::General, NewsStyle::Thin, NewsReference::None);

    let mut seen = Vec::new();
    for_each_survey_news_item(|entry| {
        seen.push(entry.r#type);
        // Mutate the queue while the survey reader guard is active (simulating another thread
        // mutating news during a crash-handler survey).
        add_item(NewsType::Economy, NewsStyle::Normal, NewsReference::None);
        delete_news_item(id);
        assert_eq!(SURVEY_READERS.load(Ordering::SeqCst), 1);
        assert!(with_news(|q| !q.retired_snapshots.is_empty()));
    });

    assert_eq!(seen, [NewsType::General]);
    assert_eq!(SURVEY_READERS.load(Ordering::SeqCst), 0);
    // Next publication reclaims every retired snapshot.
    init_news_item_structs();
    assert_eq!(with_news(|q| q.retired_snapshots.len()), 0);
}
