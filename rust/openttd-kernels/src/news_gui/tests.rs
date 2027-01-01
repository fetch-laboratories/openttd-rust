/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests for the news queue, cursors, limits, `ChangeVehicleNews`, type table and survey.

use super::*;
use crate::company_type::CompanyManagerFace;
use crate::geometry_type::Rect;
use crate::gfx_type::Colours;
use crate::json::Value;
use crate::news_type::{CompanyNewsInformation, NewsFlags};
use crate::session::set_game_mode;
use crate::settings::get_setting_from_name;
use crate::strings_func::get_encoded_string;
use crate::table::strings::{STR_JUST_RAW_STRING, STR_MESSAGE_NEWS_FORMAT};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::{CalendarYear, convert_ymd_to_date};
use crate::timer_game_economy::{EconomyDate, EconomyYear, convert_ymd_to_date as econ_ymd};
use crate::town_type::TownID;
use crate::window::installed::{NO_WINDOWS, RustWindows, install};
use crate::window_func::testing::{
    Effect as WindowEffect, open_window, set_open, take as take_windows,
};
use crate::window_gui::{WindowHandlerTable, WindowRecord};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

extern "C" fn noop_invalidate(_w: *mut WindowRecord, _data: i32, _gui_scope: u8) {}

static STATUS_BAR_HANDLER: WindowHandlerTable = WindowHandlerTable {
    on_invalidate_data: noop_invalidate,
    ..WindowHandlerTable::TEST_TABLE
};

fn open_status_bar() {
    set_open(None);
    open_window(
        WindowClass::WC_STATUS_BAR,
        WindowNumber::from_base(0),
        Rect::default(),
        None,
        &STATUS_BAR_HANDLER,
    );
}

static OPENED_NEWS: Mutex<Vec<(NewsId, NewsStyle)>> = Mutex::new(Vec::new());
static TICKER_SHOWN: AtomicBool = AtomicBool::new(false);

fn record_open_news(id: NewsId, style: NewsStyle) {
    OPENED_NEWS
        .lock()
        .expect("opened news lock")
        .push((id, style));
}

fn mock_ticker_shown() -> bool {
    TICKER_SHOWN.load(Ordering::Relaxed)
}

static TEST_WINDOWS: RustWindows = RustWindows {
    is_news_ticker_shown: mock_ticker_shown,
    open_news_window: record_open_news,
    ..NO_WINDOWS
};

fn take_opened() -> Vec<(NewsId, NewsStyle)> {
    std::mem::take(&mut *OPENED_NEWS.lock().expect("opened news lock"))
}

fn setup_normal_game() {
    install(&TEST_WINDOWS);
    set_game_mode(GameMode::GM_NORMAL);
    settings_client().sound.news_full.set(false);
    settings_client().sound.news_ticker.set(false);
    settings_client().gui.news_message_timeout.set(1);
    init_news_item_structs();
    take_opened();
    take_windows();
}

fn set_display(r#type: NewsType, display: NewsDisplay) {
    let name = news_type_data(r#type).name;
    let sd = get_setting_from_name(name).expect("news_display setting exists");
    sd.write_int(std::ptr::null_mut(), i32::from(display.to_underlying()));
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

/// Cursors stay attached to their items when newer items are inserted at the front, and
/// `ShowLastNewsMessage` cycles through history, skips `Off` types, and wraps past oldest.
#[test]
fn cursors_survive_insertion_and_last_message_wraps_skipping_off() {
    setup_normal_game();
    open_status_bar();
    set_display(NewsType::General, NewsDisplay::Full);
    set_display(NewsType::Economy, NewsDisplay::Off);
    set_display(NewsType::Advice, NewsDisplay::Summary);

    let first = add_item(NewsType::General, NewsStyle::Normal, NewsReference::None);
    let second = add_item(NewsType::Economy, NewsStyle::Normal, NewsReference::None);
    let third = add_item(NewsType::Advice, NewsStyle::Small, NewsReference::None);

    // Advance regular news cursor to `first` (stops as soon as a Full item is shown).
    move_to_next_news_item();
    assert_eq!(take_opened(), [(first, NewsStyle::Normal)]);
    assert_eq!(with_news(|q| q.current_news), Some(first));

    // Advance ticker cursor to `second` (Off -> reminder) then `third` (Summary -> ticker).
    move_to_next_ticker_item();
    assert_eq!(with_news(|q| q.statusbar_news), Some(second));
    move_to_next_ticker_item();
    assert_eq!(with_news(|q| q.statusbar_news), Some(third));

    // Insert a fourth item at the front: existing cursors must NOT shift.
    let fourth = add_item(NewsType::General, NewsStyle::Thin, NewsReference::None);
    assert_eq!(with_news(|q| q.current_news), Some(first));
    assert_eq!(with_news(|q| q.statusbar_news), Some(third));

    // Next regular move steps from `first` past `second` (Off) and `third` (Summary) to `fourth`.
    move_to_next_news_item();
    assert_eq!(take_opened(), [(fourth, NewsStyle::Thin)]);
    assert_eq!(with_news(|q| q.current_news), Some(fourth));

    // Force `fourth`, then cycle `ShowLastNewsMessage`:
    // fourth -> third (Summary, shown) -> skips second (Off) -> first (Full, shown) -> wraps to fourth.
    show_news_message(Some(fourth));
    assert_eq!(take_opened(), [(fourth, NewsStyle::Thin)]);
    assert_eq!(with_news(|q| q.forced_news), Some(fourth));

    // Inserting a new Off item while forced does not shift `_forced_news`.
    let _fifth_off = add_item(NewsType::Economy, NewsStyle::Normal, NewsReference::None);
    assert_eq!(with_news(|q| q.forced_news), Some(fourth));

    show_last_news_message();
    assert_eq!(take_opened(), [(third, NewsStyle::Small)]);
    show_last_news_message();
    assert_eq!(take_opened(), [(first, NewsStyle::Normal)]);
    show_last_news_message();
    assert_eq!(take_opened(), [(fourth, NewsStyle::Thin)]);
}

/// `DeleteNewsItem` treats `_current_news`, `_statusbar_news` and `_forced_news` distinctly:
/// matching current/statusbar cursors step to the older item, matching forced cursor clears to
/// `None` (even when `WC_STATUS_BAR` is absent so `MoveToNextNewsItem` returns early), and
/// follow-ups run only for the affected display.
#[test]
fn delete_news_item_updates_each_cursor_and_clears_forced_without_status_bar() {
    setup_normal_game();
    set_display(NewsType::General, NewsDisplay::Full);
    set_display(NewsType::Advice, NewsDisplay::Summary);

    let oldest = add_item(
        NewsType::General,
        NewsStyle::Normal,
        NewsReference::Vehicle(VehicleID::from_base(1)),
    );
    let middle = add_item(
        NewsType::General,
        NewsStyle::Normal,
        NewsReference::Vehicle(VehicleID::from_base(2)),
    );
    let newest = add_item(
        NewsType::General,
        NewsStyle::Normal,
        NewsReference::Vehicle(VehicleID::from_base(3)),
    );

    // Case 1: Deleting `_forced_news` WITHOUT a status bar (e.g. end-game screen):
    // `MoveToNextNewsItem` returns early, and `_forced_news` must be cleared to `None`, NOT
    // stepped to `oldest`. `_current_news` and `_statusbar_news` are unaffected.
    set_open(None);
    with_news_mut(|q| {
        q.forced_news = Some(middle);
        q.current_news = Some(oldest);
        q.statusbar_news = Some(newest);
    });
    take_windows();
    delete_vehicle_news(VehicleID::from_base(2), AdviceType::Invalid);
    assert_eq!(with_news(|q| q.forced_news), None);
    assert_eq!(with_news(|q| q.current_news), Some(oldest));
    assert_eq!(with_news(|q| q.statusbar_news), Some(newest));
    assert_eq!(take_opened(), Vec::new());
    // Only WC_MESSAGE_HISTORY was invalidated (no SBI_NEWS_DELETED).
    let windows = take_windows();
    assert!(!windows.iter().any(|e| matches!(
        e,
        WindowEffect::InvalidateWindowData(WindowClass::WC_STATUS_BAR, _, _, _)
    )));

    // Case 2: Deleting `_current_news` WITH a status bar advances `_current_news` to the older
    // item, then `MoveToNextNewsItem` moves to the newer item; statusbar is NOT invalidated.
    let v4 = add_item(
        NewsType::General,
        NewsStyle::Normal,
        NewsReference::Vehicle(VehicleID::from_base(4)),
    );
    open_status_bar();
    with_news_mut(|q| {
        q.current_news = Some(newest);
        q.statusbar_news = Some(oldest);
        q.forced_news = None;
    });
    take_windows();
    take_opened();
    delete_vehicle_news(VehicleID::from_base(3), AdviceType::Invalid);
    assert_eq!(take_opened(), [(v4, NewsStyle::Normal)]);
    assert_eq!(with_news(|q| q.current_news), Some(v4));
    assert_eq!(with_news(|q| q.statusbar_news), Some(oldest));
    let windows = take_windows();
    assert!(!windows.iter().any(|e| matches!(
        e,
        WindowEffect::InvalidateWindowData(WindowClass::WC_STATUS_BAR, _, _, _)
    )));

    // Case 3: Deleting `_statusbar_news` sends `SBI_NEWS_DELETED` and advances ticker only,
    // without touching `_current_news` or opening a newspaper.
    let v5 = add_item(
        NewsType::Advice,
        NewsStyle::Small,
        NewsReference::Vehicle(VehicleID::from_base(5)),
    );
    with_news_mut(|q| {
        q.statusbar_news = Some(oldest);
        q.current_news = Some(v4);
    });
    take_windows();
    take_opened();
    delete_vehicle_news(VehicleID::from_base(1), AdviceType::Invalid);
    assert_eq!(take_opened(), Vec::new());
    assert_eq!(with_news(|q| q.current_news), Some(v4));
    assert_eq!(with_news(|q| q.statusbar_news), Some(v5));
    let windows = take_windows();
    let deleted = i32::from(StatusBarInvalidate::SBI_NEWS_DELETED.to_underlying());
    let show_ticker = i32::from(StatusBarInvalidate::SBI_SHOW_TICKER.to_underlying());
    assert!(windows.iter().any(|e| matches!(
        e,
        WindowEffect::InvalidateWindowData(WindowClass::WC_STATUS_BAR, _, d, false) if *d == deleted
    )));
    assert!(windows.iter().any(|e| matches!(
        e,
        WindowEffect::InvalidateWindowData(WindowClass::WC_STATUS_BAR, _, d, false) if *d == show_ticker
    )));
}

/// Queue limits: `MAX_NEWS_AMOUNT` (1,024), `MIN_NEWS_AMOUNT` (30), age * timeout expiry,
/// reverse-walk stop before testing, `GM_MENU` drop, and `_last_clean_month` persistence across
/// `InitNewsItemStructs`.
#[test]
fn limits_age_cleanup_menu_drop_and_clean_month() {
    setup_normal_game();

    // GM_MENU drops items immediately.
    set_game_mode(GameMode::GM_MENU);
    add_news_item(AddNewsItemArgs::new(
        get_encoded_string(StringID::from_base(1), &[]),
        NewsType::General,
        NewsStyle::Normal,
        NewsFlags::default(),
    ));
    assert_eq!(news_len(), 0);
    set_game_mode(GameMode::GM_NORMAL);

    // 1,025 insertions keep 1,024 items and drop the oldest.
    let first = add_item(NewsType::General, NewsStyle::Normal, NewsReference::None);
    for _ in 1..=MAX_NEWS_AMOUNT {
        add_item(NewsType::General, NewsStyle::Normal, NewsReference::None);
    }
    assert_eq!(news_len(), MAX_NEWS_AMOUNT);
    assert!(with_news_item(first, |_| ()).is_none());

    // Old-item cleanup stops at `MIN_NEWS_AMOUNT` (30) walking from oldest to newest.
    init_news_item_structs();
    crate::timer_game_economy::set_date(econ_ymd(EconomyYear::from_base(2000), 0, 1), 0);
    settings_client().gui.news_message_timeout.set(2);
    // Economy has age 30 -> timeout 2 => expires after 60 days (strictly `now - 60 > item_date`).
    let mut ids = Vec::new();
    for _ in 0..35 {
        ids.push(add_item(
            NewsType::Economy,
            NewsStyle::Normal,
            NewsReference::None,
        ));
    }
    // At day +60: `now - 60 == item_date` -> NOT strictly greater, nothing deleted.
    let d0 = economy_date().base();
    crate::timer_game_economy::set_date(EconomyDate::from_base(d0 + 60), 0);
    remove_old_news_items();
    assert_eq!(news_len(), 35);

    // At day +61: oldest 5 deleted, newest 30 kept (`MIN_NEWS_AMOUNT`).
    crate::timer_game_economy::set_date(EconomyDate::from_base(d0 + 61), 0);
    remove_old_news_items();
    assert_eq!(news_len(), MIN_NEWS_AMOUNT);
    for &gone in &ids[..5] {
        assert!(with_news_item(gone, |_| ()).is_none());
    }
    for &kept in &ids[5..] {
        assert!(with_news_item(kept, |_| ()).is_some());
    }

    // `_last_clean_month` is NOT reset by `InitNewsItemStructs`.
    set_open(None);
    // Move to month 4 (May) so `news_loop` updates `_last_clean_month` to 4.
    crate::timer_game_economy::set_date(econ_ymd(EconomyYear::from_base(2000), 4, 1), 0);
    news_loop();
    assert_eq!(with_news(|q| q.last_clean_month), 4);
    init_news_item_structs();
    assert_eq!(with_news(|q| q.last_clean_month), 4);
}

/// `ChangeVehicleNews` preserves the original by-value `ChangeObject` quirk: neither `ref1` nor
/// `ref2` is changed from `from_index` to `to_index`; only items that already have
/// `ref1 == Vehicle(to_index)` and `NewsFlag::VehicleParam0` have parameter 0 replaced.
#[test]
fn change_vehicle_news_preserves_original_by_value_quirk() {
    setup_normal_game();
    let old_vid = VehicleID::from_base(10);
    let new_vid = VehicleID::from_base(20);
    let make_headline = |v: u64| {
        get_encoded_string(
            StringID::from_base(0x100),
            &[StringParameterData::Integer(v)],
        )
    };

    // Item referencing old_vid: ref1/ref2 stay old_vid and headline is untouched.
    add_news_item(AddNewsItemArgs {
        ref1: NewsReference::Vehicle(old_vid),
        ref2: NewsReference::Vehicle(old_vid),
        ..AddNewsItemArgs::new(
            make_headline(10),
            NewsType::Advice,
            NewsStyle::Small,
            NewsFlags::new(&[NewsFlag::VehicleParam0]),
        )
    });
    let old_item = news_id_at(0).unwrap();

    // Item already referencing new_vid with VehicleParam0: param 0 is replaced with new_vid.
    add_news_item(AddNewsItemArgs {
        ref1: NewsReference::Vehicle(new_vid),
        ..AddNewsItemArgs::new(
            make_headline(99),
            NewsType::Advice,
            NewsStyle::Small,
            NewsFlags::new(&[NewsFlag::VehicleParam0]),
        )
    });
    let new_item = news_id_at(0).unwrap();

    // Item already referencing new_vid WITHOUT VehicleParam0: headline is untouched.
    add_news_item(AddNewsItemArgs {
        ref1: NewsReference::Vehicle(new_vid),
        ..AddNewsItemArgs::new(
            make_headline(77),
            NewsType::ArrivalCompany,
            NewsStyle::Thin,
            NewsFlags::default(),
        )
    });
    let no_flag_item = news_id_at(0).unwrap();

    change_vehicle_news(old_vid, new_vid);

    assert_eq!(
        with_news_item(old_item, |ni| (ni.ref1, ni.ref2, ni.headline.clone())),
        Some((
            NewsReference::Vehicle(old_vid),
            NewsReference::Vehicle(old_vid),
            make_headline(10),
        ))
    );
    assert_eq!(
        with_news_item(new_item, |ni| ni.headline.clone()),
        Some(make_headline(20))
    );
    assert_eq!(
        with_news_item(no_flag_item, |ni| ni.headline.clone()),
        Some(make_headline(77))
    );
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

/// `survey_recent_news` writes up to 33 items (newest first), formats 1-based zero-padded month
/// and day, formats company news via `STR_MESSAGE_NEWS_FORMAT`, and serialises references.
#[test]
fn survey_recent_news_formats_up_to_33_items_newest_first() {
    setup_normal_game();
    let plain_id = StringID::from_base(0x200);
    let title_id = StringID::from_base(0x201);
    let mut news_format = crate::language::testing::code(crate::control_codes::SCC_STRING);
    news_format.extend_from_slice(b" - ");
    news_format.extend(crate::language::testing::code(
        crate::control_codes::SCC_RAW_STRING_POINTER,
    ));
    crate::language::testing::install_strings(&[
        crate::language::testing::numbers(plain_id, 1),
        crate::language::testing::numbers(title_id, 0),
        (
            STR_JUST_RAW_STRING,
            crate::language::testing::code(crate::control_codes::SCC_RAW_STRING_POINTER),
        ),
        (STR_MESSAGE_NEWS_FORMAT, news_format),
    ]);
    // 2000-01-05 (month 0 -> printed as 01, day 5 -> printed as 05).
    let date = convert_ymd_to_date(CalendarYear::from_base(2000), 0, 5);
    crate::timer_game_calendar::set_date(date, 0);

    // Push 34 plain items (0..34), then 1 company item (newest -> index 0 in survey).
    for i in 0_u16..34 {
        add_news_item(AddNewsItemArgs {
            ref1: NewsReference::Tile(TileIndex::from_base(100 + u32::from(i))),
            ref2: NewsReference::Town(TownID::from_base(i)),
            ..AddNewsItemArgs::new(
                get_encoded_string(plain_id, &[StringParameterData::Integer(u64::from(i))]),
                NewsType::General,
                NewsStyle::Thin,
                NewsFlags::default(),
            )
        });
    }
    let cni = CompanyNewsInformation {
        company_name: b"Acme".to_vec(),
        president_name: b"Jane".to_vec(),
        other_company_name: Vec::new(),
        title: title_id,
        face: CompanyManagerFace::default(),
        colour: Colours::COLOUR_BLUE,
    };
    add_news_item(AddNewsItemArgs {
        ref1: NewsReference::None,
        ref2: NewsReference::Vehicle(VehicleID::from_base(42)),
        data: Some(Box::new(cni)),
        ..AddNewsItemArgs::new(
            EncodedString::from_encoded(
                get_encoded_string(plain_id, &[StringParameterData::Integer(99)]).as_bytes(),
            ),
            NewsType::CompanyInfo,
            NewsStyle::Company,
            NewsFlags::default(),
        )
    });

    let mut value = Value::Null;
    crate::survey::survey_recent_news(&mut value);
    let Value::Array(ref entries) = value else {
        panic!("expected JSON array");
    };
    // 35 items queued, original `if (++i > 32) break;` writes 33.
    assert_eq!(entries.len(), 33);

    // Newest entry is the company news item.
    let expected_title = crate::news_func::testing::formatted(title_id.base(), &[]);
    let expected_body = crate::news_func::testing::formatted(plain_id.base(), &[99]);
    let expected_first = format!(
        "(2000-01-05) String: {} - {}, Type: 4, Ref1: 0, 0, Ref2: 2, 42",
        String::from_utf8_lossy(&expected_title),
        String::from_utf8_lossy(&expected_body),
    );
    assert_eq!(entries[0].string(), expected_first.as_bytes());

    // Second entry is plain item #33 (Ref1: Tile 133 -> index 1, Ref2: Town 33 -> index 5).
    let expected_33 = crate::news_func::testing::formatted(plain_id.base(), &[33]);
    let expected_second = format!(
        "(2000-01-05) String: {}, Type: 15, Ref1: 1, 133, Ref2: 5, 33",
        String::from_utf8_lossy(&expected_33),
    );
    assert_eq!(entries[1].string(), expected_second.as_bytes());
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
