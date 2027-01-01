/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The news queue, display rules and message-lifecycle functions (`news_gui.cpp`).
//!
//! The queue, its three cursors (`_forced_news`, `_current_news`, `_statusbar_news`),
//! `NewsWindow::duration`, `_last_clean_month` and `_news_type_data` live here in the core;
//! `NewsWindow` and `MessageHistoryWindow` live in `openttd-gui/src/news_gui.rs` and reach the
//! queue through this module's accessors.
//!
//! Contract: every access to [`NEWS`] holds the game-state mutex and borrows through `RefCell`,
//! so same-thread reentry panics rather than aliasing. Every borrow of [`NEWS`] ends before
//! invalidating, opening or closing a window or playing a sound. Crash-handler survey reads
//! ([`for_each_survey_news_item`]) never touch [`NEWS`]; they traverse an atomically published
//! immutable snapshot kept alive while [`SURVEY_READERS`] is non-zero.

use crate::engine::is_enabled as engine_is_enabled;
use crate::engine_capabilities::{EnginePoolSource, get_if_valid as engine_get_if_valid};
use crate::game_state::GameState;
use crate::industry_type::IndustryID;
use crate::news_func::AddNewsItemArgs;
use crate::news_type::{
    AdviceType, NewsDisplay, NewsFlag, NewsItem, NewsReference, NewsStyle, NewsType, NewsTypeData,
};
use crate::openttd::GameMode;
use crate::services_assert::{native_assert, not_reached};
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::sound::snd_play_fx;
use crate::sound_type::SoundFx;
use crate::station_type::StationID;
use crate::statusbar_gui::StatusBarInvalidate;
use crate::strings_func::get_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::STR_MESSAGE_NEWS_FORMAT;
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_common::{Month, economy_date, economy_month};
use crate::vehicle_type::VehicleID;
use crate::window::installed::{is_news_ticker_shown, open_news_window};
use crate::window_func::{close_window_by_id, find_window_by_id, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

/// Preferred minimum amount of news messages (`MIN_NEWS_AMOUNT`).
const MIN_NEWS_AMOUNT: usize = 30;
/// Do not exceed this number of news messages (`MAX_NEWS_AMOUNT`).
const MAX_NEWS_AMOUNT: usize = 1 << 10;

/// Per-`NewsType` data (`_news_type_data`).
pub(crate) const NEWS_TYPE_DATA: [NewsTypeData; NewsType::End.to_underlying() as usize] = [
    //                name,                            age, sound,
    NewsTypeData::new(b"news_display.arrival_player", 60, SoundFx::SND_1D_APPLAUSE), // NewsType::ArrivalCompany
    NewsTypeData::new(b"news_display.arrival_other", 60, SoundFx::SND_1D_APPLAUSE), // NewsType::ArrivalOther
    NewsTypeData::new(b"news_display.accident", 90, SoundFx::SND_BEGIN), // NewsType::Accident
    NewsTypeData::new(b"news_display.accident_other", 90, SoundFx::SND_BEGIN), // NewsType::AccidentOther
    NewsTypeData::new(b"news_display.company_info", 60, SoundFx::SND_BEGIN), // NewsType::CompanyInfo
    NewsTypeData::new(b"news_display.open", 90, SoundFx::SND_BEGIN), // NewsType::IndustryOpen
    NewsTypeData::new(b"news_display.close", 90, SoundFx::SND_BEGIN), // NewsType::IndustryClose
    NewsTypeData::new(b"news_display.economy", 30, SoundFx::SND_BEGIN), // NewsType::Economy
    NewsTypeData::new(b"news_display.production_player", 30, SoundFx::SND_BEGIN), // NewsType::IndustryCompany
    NewsTypeData::new(b"news_display.production_other", 30, SoundFx::SND_BEGIN), // NewsType::IndustryOther
    NewsTypeData::new(b"news_display.production_nobody", 30, SoundFx::SND_BEGIN), // NewsType::IndustryNobody
    NewsTypeData::new(b"news_display.advice", 150, SoundFx::SND_BEGIN), // NewsType::Advice
    NewsTypeData::new(b"news_display.new_vehicles", 30, SoundFx::SND_1E_NEW_ENGINE), // NewsType::NewVehicles
    NewsTypeData::new(b"news_display.acceptance", 90, SoundFx::SND_BEGIN), // NewsType::Acceptance
    NewsTypeData::new(b"news_display.subsidies", 180, SoundFx::SND_BEGIN), // NewsType::Subsidies
    NewsTypeData::new(b"news_display.general", 60, SoundFx::SND_BEGIN),    // NewsType::General
];

/// Stable handle to an entry in the news queue. Strictly increases on every insertion, so entries
/// in the `VecDeque` (newest at front, oldest at back) have strictly descending IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NewsId(u64);

/// One entry in the news queue.
struct Entry {
    id: NewsId,
    item: NewsItem,
}

/// Maximum number of recent items published to the crash-safe survey snapshot
/// (`if (++i > 32) break;` in `SurveyRecentNews` writes up to 33 entries).
const MAX_SURVEY_NEWS: usize = 33;

/// Immutable snapshot of one news item published for lock-free crash-log survey traversal.
pub(crate) struct SurveyNewsEntry {
    /// Calendar date of the news item.
    pub(crate) date: CalendarDate,
    /// Encoded headline string.
    headline: EncodedString,
    /// Company-news title string, when this item has `CompanyNewsInformation`.
    company_title: Option<StringID>,
    /// News category.
    pub(crate) r#type: NewsType,
    /// First reference.
    pub(crate) ref1: NewsReference,
    /// Second reference.
    pub(crate) ref2: NewsReference,
}

impl SurveyNewsEntry {
    /// Extract the survey fields from a [`NewsItem`].
    fn from_item(item: &NewsItem) -> Self {
        Self {
            date: item.date,
            headline: item.headline.clone(),
            company_title: item.data.as_deref().map(|cni| cni.title),
            r#type: item.r#type,
            ref1: item.ref1,
            ref2: item.ref2,
        }
    }

    /// Format the item text as `NewsItem::GetStatusText` does for `SurveyRecentNews`.
    pub(crate) fn get_status_text(&self) -> Vec<u8> {
        let headline = self.headline.get_decoded_string();
        if let Some(title) = self.company_title {
            get_string(
                STR_MESSAGE_NEWS_FORMAT,
                [
                    StringParameterData::Integer(title.base().into()),
                    StringParameterData::String(&headline),
                ],
            )
        } else {
            headline
        }
    }
}

/// Published immutable snapshot of the newest [`MAX_SURVEY_NEWS`] items.
/// Replaced atomically by the game thread after each queue-contents mutation; read lock-free by
/// `survey_recent_news` under [`SURVEY_READERS`].
static SURVEY_SNAPSHOT: AtomicPtr<Vec<SurveyNewsEntry>> = AtomicPtr::new(std::ptr::null_mut());

/// Count of active lock-free survey readers. Writers defer freeing retired snapshots while this is
/// non-zero. Readers increment before loading [`SURVEY_SNAPSHOT`] and decrement on normal return.
static SURVEY_READERS: AtomicUsize = AtomicUsize::new(0);

/// RAII guard for [`SURVEY_READERS`]. If a crash-handler read faults and leaves via `longjmp` or
/// SEH, the count stays non-zero so retired snapshots remain allocated until process exit.
struct SurveyReaderGuard;

impl SurveyReaderGuard {
    fn enter() -> Self {
        SURVEY_READERS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for SurveyReaderGuard {
    fn drop(&mut self) {
        SURVEY_READERS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The news queue and its cursors (`_news`, `_forced_news`, `_current_news`, `_statusbar_news`,
/// `NewsWindow::duration`, `_last_clean_month`).
struct NewsQueue {
    /// List of news, with newest items at the start (`_news`).
    items: VecDeque<Entry>,
    /// Next monotonically increasing item identifier.
    next_id: u64,
    /// Forced news item (`_forced_news`).
    /// Users can force an item by accessing the history or "last message".
    /// If the message being shown was forced by the user, its ID is stored here;
    /// otherwise `None` represents `std::end(_news)`.
    forced_news: Option<NewsId>,
    /// Current news item (last item shown regularly, `_current_news`); `None` is `std::end(_news)`.
    current_news: Option<NewsId>,
    /// Current status bar news item (`_statusbar_news`); `None` is `std::end(_news)`.
    statusbar_news: Option<NewsId>,
    /// Remaining time for showing the current news message (`NewsWindow::duration`).
    duration: i32,
    /// Last economy month when old news items were cleaned (`_last_clean_month`).
    /// Not reset by `InitNewsItemStructs`.
    last_clean_month: Month,
    /// Retired survey snapshots awaiting reclamation once [`SURVEY_READERS`] reaches zero.
    retired_snapshots: Vec<*mut Vec<SurveyNewsEntry>>,
}

impl NewsQueue {
    const fn new() -> Self {
        Self {
            items: VecDeque::new(),
            next_id: 1,
            forced_news: None,
            current_news: None,
            statusbar_news: None,
            duration: 0,
            last_clean_month: 0,
            retired_snapshots: Vec::new(),
        }
    }

    /// Publish a fresh immutable snapshot of the newest [`MAX_SURVEY_NEWS`] items to
    /// [`SURVEY_SNAPSHOT`] and reclaim retired snapshots when no survey reader is active.
    #[expect(
        unsafe_code,
        reason = "reclaims Box::into_raw survey snapshots after atomic swap with zero active readers"
    )]
    fn publish_survey_snapshot(&mut self) {
        let entries: Vec<SurveyNewsEntry> = self
            .items
            .iter()
            .take(MAX_SURVEY_NEWS)
            .map(|entry| SurveyNewsEntry::from_item(&entry.item))
            .collect();
        let new_ptr = Box::into_raw(Box::new(entries));
        let old_ptr = SURVEY_SNAPSHOT.swap(new_ptr, Ordering::SeqCst);
        if !old_ptr.is_null() {
            self.retired_snapshots.push(old_ptr);
        }
        if SURVEY_READERS.load(Ordering::SeqCst) == 0 {
            for ptr in self.retired_snapshots.drain(..) {
                // SAFETY: `ptr` came from `Box::into_raw` above, was unlinked by `swap(...,
                // SeqCst)` before this `SeqCst` load observed zero readers, and any reader
                // entering after this point increments `SURVEY_READERS` (`SeqCst`) before loading
                // `SURVEY_SNAPSHOT` (`SeqCst`), so no reader can hold a reference to `ptr`.
                unsafe { drop(Box::from_raw(ptr)) };
            }
        }
    }

    /// Position of `id` in `items` (sorted in strictly descending order of `Entry::id`).
    fn find_pos(&self, id: NewsId) -> Option<usize> {
        self.items.binary_search_by(|entry| id.cmp(&entry.id)).ok()
    }

    /// Look up the item for `id`.
    fn get(&self, id: NewsId) -> Option<&NewsItem> {
        self.find_pos(id).map(|pos| &self.items[pos].item)
    }

    /// `std::begin(_news)`: newest item, or `None` (`std::end(_news)`) when empty.
    fn begin(&self) -> Option<NewsId> {
        self.items.front().map(|entry| entry.id)
    }

    /// `std::next(cursor)`: next older item (toward the back), or `None` (`std::end(_news)`).
    fn next(&self, cursor: Option<NewsId>) -> Option<NewsId> {
        let id = cursor?;
        let pos = self.find_pos(id)?;
        self.items.get(pos + 1).map(|entry| entry.id)
    }

    /// `--cursor`: next newer item (toward the front). For `None` (`std::end(_news)`), returns the
    /// oldest item (back of the list).
    fn prev(&self, cursor: Option<NewsId>) -> Option<NewsId> {
        match cursor {
            None => self.items.back().map(|entry| entry.id),
            Some(id) => {
                let pos = self.find_pos(id)?;
                pos.checked_sub(1).map(|p| self.items[p].id)
            }
        }
    }

    /// Insert `item` at the front (`_news.emplace_front(...)`) and return its [`NewsId`].
    fn push_front(&mut self, item: NewsItem) -> NewsId {
        let id = NewsId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push_front(Entry { id, item });
        id
    }
}

/// Process-wide news state. `RefCell` enforces non-reentrant borrowing on the game thread so
/// safe callbacks cannot alias `&NewsQueue` with `&mut NewsQueue`.
static NEWS: GameState<RefCell<NewsQueue>> = GameState::new(RefCell::new(NewsQueue::new()));

/// Borrow [`NEWS`] for reading. Panics if a callback re-enters a writer on the same thread.
#[expect(unsafe_code, reason = "borrows the serialized news queue via RefCell")]
fn with_news<R>(read: impl FnOnce(&NewsQueue) -> R) -> R {
    // SAFETY: Non-crash accesses are serialized by the game-state mutex; `RefCell` enforces
    // same-thread aliasing rules dynamically across callbacks.
    read(&unsafe { &*NEWS.get() }.borrow())
}

/// Borrow [`NEWS`] for mutation. Panics if a callback re-enters any borrow on the same thread.
#[expect(
    unsafe_code,
    reason = "borrows the serialized news queue mutably via RefCell"
)]
fn with_news_mut<R>(change: impl FnOnce(&mut NewsQueue) -> R) -> R {
    // SAFETY: As in `with_news`.
    change(&mut unsafe { &*NEWS.get() }.borrow_mut())
}

/// The [`NewsTypeData`] row for `r#type`.
fn news_type_data(r#type: NewsType) -> &'static NewsTypeData {
    &NEWS_TYPE_DATA[usize::from(r#type.to_underlying())]
}

/// Visit the published snapshot of recent news items, newest first, for
/// [`crate::survey::survey_recent_news`].
///
/// Takes no lock and never touches [`NEWS`]: the game thread atomically publishes immutable
/// snapshots to [`SURVEY_SNAPSHOT`] and defers freeing retired snapshots while
/// [`SURVEY_READERS`] is non-zero, so a crashing thread reads a valid, immutable slice even if
/// another thread is mutating [`NEWS`] or was interrupted mid-mutation.
#[expect(
    unsafe_code,
    reason = "reads an atomically published immutable survey snapshot under SURVEY_READERS"
)]
pub(crate) fn for_each_survey_news_item(mut visit: impl FnMut(&SurveyNewsEntry)) {
    let _guard = SurveyReaderGuard::enter();
    let ptr = SURVEY_SNAPSHOT.load(Ordering::SeqCst);
    if ptr.is_null() {
        return;
    }
    // SAFETY: `ptr` was published by `Box::into_raw` with `SeqCst` and is never mutated after
    // publication. Because `SurveyReaderGuard::enter()` incremented `SURVEY_READERS` (`SeqCst`)
    // before this `SeqCst` load, `publish_survey_snapshot` cannot reclaim `ptr` until `_guard`
    // drops.
    let entries = unsafe { &*ptr };
    for entry in entries {
        visit(entry);
    }
}

/// Borrow a news item by its [`NewsId`], or return `None` if it is no longer in the queue.
/// The closure must not enter windows or mutate the news queue.
#[must_use]
pub fn with_news_item<R>(id: NewsId, read: impl FnOnce(&NewsItem) -> R) -> Option<R> {
    with_news(|q| q.get(id).map(read))
}

/// `GetStatusbarNews`: borrow the current status bar news item, if any.
/// The closure must not enter windows or mutate the news queue.
#[must_use]
pub fn with_statusbar_news<R>(read: impl FnOnce(&NewsItem) -> R) -> Option<R> {
    with_news(|q| q.statusbar_news.and_then(|id| q.get(id)).map(read))
}

/// Number of news items currently stored.
#[must_use]
pub fn news_len() -> usize {
    with_news(|q| q.items.len())
}

/// Whether no news items are stored.
#[must_use]
pub fn news_is_empty() -> bool {
    with_news(|q| q.items.is_empty())
}

/// The [`NewsId`] at `index` (0 is newest), if in bounds.
#[must_use]
pub fn news_id_at(index: usize) -> Option<NewsId> {
    with_news(|q| q.items.get(index).map(|entry| entry.id))
}

/// Visit the items in `range` (from `Scrollbar::visible_range`), newest to oldest.
/// The closure must not enter windows or mutate the news queue.
pub fn for_each_news_in_range(range: Range<usize>, mut visit: impl FnMut(&NewsItem)) {
    with_news(|q| {
        for idx in range {
            if let Some(entry) = q.items.get(idx) {
                visit(&entry.item);
            }
        }
    });
}

/// Set `NewsWindow::duration`.
pub fn set_news_duration(duration: i32) {
    with_news_mut(|q| q.duration = duration);
}

/// Decrement `NewsWindow::duration` by `delta_ms` while positive (`NewsWindow::OnRealtimeTick`).
pub fn decrement_news_duration(delta_ms: u32) {
    with_news_mut(|q| {
        if q.duration > 0 {
            q.duration = q.duration.wrapping_sub(delta_ms.cast_signed());
        }
    });
}

/// Clear `_forced_news` to `std::end(_news)` (`NewsWindow::OnClick` on `WID_N_CLOSEBOX`).
pub fn clear_forced_news() {
    with_news_mut(|q| q.forced_news = None);
}

/// `ShowNewspaper`: open up an own newspaper window for the news item.
fn show_newspaper(id: NewsId, r#type: NewsType, style: NewsStyle) {
    let sound = news_type_data(r#type).sound;
    if sound != SoundFx::SND_BEGIN && settings_client().sound.news_full.get() {
        snd_play_fx(sound.into());
    }

    open_news_window(id, style);
}

/// `ShowTicker`: show news item in the ticker.
fn show_ticker(id: NewsId) {
    if settings_client().sound.news_ticker.get() {
        snd_play_fx(SoundFx::SND_16_NEWS_TICKER.into());
    }

    with_news_mut(|q| q.statusbar_news = Some(id));
    invalidate_window_data(
        WindowClass::WC_STATUS_BAR,
        WindowNumber::from_base(0),
        StatusBarInvalidate::SBI_SHOW_TICKER.to_underlying().into(),
        false,
    );
}

/// `InitNewsItemStructs`: initialize the news-items data structures.
pub(crate) fn init_news_item_structs() {
    with_news_mut(|q| {
        q.items.clear();
        q.forced_news = None;
        q.current_news = None;
        q.statusbar_news = None;
        q.duration = 0;
        q.publish_survey_snapshot();
    });
}

/// `ReadyForNextTickerItem`: are we ready to show another ticker item?
/// Only if nothing is in the newsticker is displayed.
fn ready_for_next_ticker_item() -> bool {
    if with_news(|q| q.statusbar_news.is_none()) {
        return true;
    }

    // Ticker message
    // Check if the status bar message is still being displayed?
    !is_news_ticker_shown()
}

/// `ReadyForNextNewsItem`: are we ready to show another news item?
/// Only if no newspaper is displayed.
fn ready_for_next_news_item() -> bool {
    let (no_news, duration) = with_news(|q| {
        (
            q.forced_news.is_none() && q.current_news.is_none(),
            q.duration,
        )
    });
    if no_news {
        return true;
    }

    // neither newsticker nor newspaper are running
    duration <= 0
        || find_window_by_id(WindowClass::WC_NEWS_WINDOW, WindowNumber::from_base(0)).is_none()
}

/// What [`move_to_next_ticker_item`] decided after advancing `_statusbar_news`.
enum TickerAction {
    Reminder,
    Show(NewsId),
}

/// `MoveToNextTickerItem`: move to the next ticker item.
fn move_to_next_ticker_item() {
    // There is no status bar, so no reason to show news;
    // especially important with the end game screen when
    // there is no status bar but possible news.
    if find_window_by_id(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0)).is_none() {
        return;
    }

    let action = with_news_mut(|q| {
        // No news to move to.
        if q.items.is_empty() {
            return None;
        }

        // if we're not at the latest item, then move on
        while q.statusbar_news != q.begin() {
            q.statusbar_news = q.prev(q.statusbar_news);
            let Some(id) = q.statusbar_news else {
                break;
            };
            let Some(ni) = q.get(id) else {
                break;
            };
            let r#type = ni.r#type;
            let data = news_type_data(r#type);

            // check the date, don't show too old items
            if economy_date().base().wrapping_sub(i32::from(data.age)) > ni.economy_date.base() {
                continue;
            }

            match data.get_display() {
                NewsDisplay::Off => {
                    // Show nothing only a small reminder in the status bar.
                    return Some(TickerAction::Reminder);
                }
                NewsDisplay::Summary => {
                    // Show ticker.
                    return Some(TickerAction::Show(id));
                }
                NewsDisplay::Full => {
                    // Show newspaper, skipped here.
                }
                _ => not_reached(),
            }
        }
        None
    });

    match action {
        Some(TickerAction::Reminder) => invalidate_window_data(
            WindowClass::WC_STATUS_BAR,
            WindowNumber::from_base(0),
            StatusBarInvalidate::SBI_SHOW_REMINDER
                .to_underlying()
                .into(),
            false,
        ),
        Some(TickerAction::Show(id)) => show_ticker(id),
        None => {}
    }
}

/// `MoveToNextNewsItem`: move to the next news item.
fn move_to_next_news_item() {
    // There is no status bar, so no reason to show news;
    // especially important with the end game screen when
    // there is no status bar but possible news.
    if find_window_by_id(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0)).is_none() {
        return;
    }

    // close the newspapers window if shown
    close_window_by_id(
        WindowClass::WC_NEWS_WINDOW,
        WindowNumber::from_base(0),
        true,
        0,
    );

    let next_news = with_news_mut(|q| {
        q.forced_news = None;

        // No news to move to.
        if q.items.is_empty() {
            return None;
        }

        // if we're not at the latest item, then move on
        while q.current_news != q.begin() {
            q.current_news = q.prev(q.current_news);
            let Some(id) = q.current_news else {
                break;
            };
            let Some(ni) = q.get(id) else {
                break;
            };
            let r#type = ni.r#type;
            let data = news_type_data(r#type);

            // check the date, don't show too old items
            if economy_date().base().wrapping_sub(i32::from(data.age)) > ni.economy_date.base() {
                continue;
            }

            match data.get_display() {
                NewsDisplay::Off | NewsDisplay::Summary => {
                    // Off: show nothing (only a small reminder in the status bar);
                    // Summary: show ticker. Both are skipped here.
                }
                NewsDisplay::Full => {
                    // Show newspaper.
                    return Some((id, r#type, ni.style));
                }
                _ => not_reached(),
            }
        }
        None
    });

    if let Some((id, r#type, style)) = next_news {
        show_newspaper(id, r#type, style);
    }
}

/// `DeleteNewsItem`: delete a news item from the queue.
fn delete_news_item(ni: NewsId) {
    let (update_current_news, update_statusbar_news) = with_news_mut(|q| {
        let update_current_news = q.forced_news == Some(ni) || q.current_news == Some(ni);
        let update_statusbar_news = q.statusbar_news == Some(ni);

        if update_current_news {
            // When we're the current news, go to the next older item first;
            // we just possibly made that the last news item.
            if q.current_news == Some(ni) {
                q.current_news = q.next(q.current_news);
            }
            if q.forced_news == Some(ni) {
                q.forced_news = None;
            }
        }

        if update_statusbar_news {
            // When we're the current news, go to the next older item first;
            // we just possibly made that the last news item.
            q.statusbar_news = q.next(q.statusbar_news);
        }

        // Delete the news from the news queue.
        if let Some(pos) = q.find_pos(ni) {
            q.items.remove(pos);
            q.publish_survey_snapshot();
        }

        (update_current_news, update_statusbar_news)
    });

    if update_current_news {
        // About to remove the currently forced item (shown as newspapers) ||
        // about to remove the currently displayed item (newspapers)
        move_to_next_news_item();
    }

    if update_statusbar_news {
        // About to remove the currently displayed item (ticker, or just a reminder)
        invalidate_window_data(
            WindowClass::WC_STATUS_BAR,
            WindowNumber::from_base(0),
            StatusBarInvalidate::SBI_NEWS_DELETED.to_underlying().into(),
            false,
        ); // invalidate the statusbar
        move_to_next_ticker_item();
    }
}

/// `AddNewsItem`: add a new news item to be shown.
pub(crate) fn add_news_item(args: AddNewsItemArgs) {
    #[cfg(test)]
    crate::news_func::testing::record_news(&args);

    if game_mode() == GameMode::GM_MENU {
        return;
    }

    // Create new news item node
    let overflow = with_news_mut(|q| {
        q.push_front(NewsItem::new(args));
        q.publish_survey_snapshot();
        // Keep the number of stored news items to a manageable number
        (q.items.len() > MAX_NEWS_AMOUNT).then(|| q.items.back().map(|e| e.id))?
    });

    if let Some(oldest) = overflow {
        delete_news_item(oldest);
    }

    invalidate_window_data(
        WindowClass::WC_MESSAGE_HISTORY,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `SerialiseNewsReference`: encode a `NewsReference` for serialisation, e.g. for writing in the
/// crash log.
#[must_use]
pub(crate) const fn serialise_news_reference(reference: NewsReference) -> u32 {
    match reference {
        NewsReference::None => 0,
        NewsReference::Tile(t) => t.base(),
        NewsReference::Vehicle(v) => v.base(),
        NewsReference::Station(s) => s.base() as u32,
        NewsReference::Industry(i) => i.base() as u32,
        NewsReference::Town(t) => t.base() as u32,
        NewsReference::Engine(e) => e.base() as u32,
    }
}

/// `DeleteNews`: delete news items by predicate, and invalidate the message history if necessary.
/// Walks from oldest to newest and stops if the number of remaining items reaches `min` (when
/// `min > 0`) before testing the item.
fn delete_news(min: usize, mut predicate: impl FnMut(&NewsItem) -> bool) {
    let mut dirty = false;
    let mut cursor = with_news(|q| q.items.back().map(|e| e.id));

    while let Some(id) = cursor {
        let step = with_news(|q| {
            if min > 0 && q.items.len() <= min {
                return None;
            }
            let pos = q.find_pos(id)?;
            let next_newer = pos.checked_sub(1).map(|p| q.items[p].id);
            let should_delete = predicate(&q.items[pos].item);
            Some((next_newer, should_delete))
        });

        let Some((next_newer, should_delete)) = step else {
            break;
        };

        if should_delete {
            delete_news_item(id);
            dirty = true;
        }
        cursor = next_newer;
    }

    if dirty {
        invalidate_window_data(
            WindowClass::WC_MESSAGE_HISTORY,
            WindowNumber::from_base(0),
            0,
            false,
        );
    }
}

/// `HasReferenceObject`: whether either `ref1` or `ref2` equals `target`.
fn has_reference_object(ni: &NewsItem, target: NewsReference) -> bool {
    ni.ref1 == target || ni.ref2 == target
}

/// `DeleteVehicleNews`: delete news with a given advice type about a vehicle.
/// When `advice_type` is `AdviceType::Invalid` all news about the vehicle gets deleted.
pub(crate) fn delete_vehicle_news(vid: VehicleID, advice_type: AdviceType) {
    #[cfg(test)]
    crate::news_func::testing::record_delete_vehicle_news(vid, advice_type);

    let target = NewsReference::Vehicle(vid);
    delete_news(0, |ni| {
        has_reference_object(ni, target)
            && (advice_type == AdviceType::Invalid || ni.advice_type == advice_type)
    });
}

/// `DeleteStationNews`: remove news regarding given station so there are no 'unknown station now
/// accepts Mail' or 'First train arrived at unknown station' news items.
pub(crate) fn delete_station_news(sid: StationID) {
    #[cfg(test)]
    crate::news_func::testing::record_delete_station_news(sid);

    let target = NewsReference::Station(sid);
    delete_news(0, |ni| has_reference_object(ni, target));
}

/// `DeleteIndustryNews`: remove news regarding given industry.
pub(crate) fn delete_industry_news(iid: IndustryID) {
    #[cfg(test)]
    crate::news_func::testing::record_delete_industry_news(iid);

    let target = NewsReference::Industry(iid);
    delete_news(0, |ni| has_reference_object(ni, target));
}

/// `IsInvalidEngineNews`: whether `reference` names an engine that is invalid or disabled.
fn is_invalid_engine_news(s: &(impl EnginePoolSource + ?Sized), reference: NewsReference) -> bool {
    let NewsReference::Engine(eid) = reference else {
        return false;
    };
    engine_get_if_valid(s, eid).is_none_or(|e| !engine_is_enabled(e))
}

/// `DeleteInvalidEngineNews`: remove engine announcements for invalid engines.
pub(crate) fn delete_invalid_engine_news(s: &(impl EnginePoolSource + ?Sized)) {
    delete_news(0, |ni| {
        is_invalid_engine_news(s, ni.ref1) || is_invalid_engine_news(s, ni.ref2)
    });
}

/// `RemoveOldNewsItems`: remove expired news items while keeping at least `MIN_NEWS_AMOUNT`.
fn remove_old_news_items() {
    let now = economy_date().base();
    let timeout = i32::from(settings_client().gui.news_message_timeout.get());
    delete_news(MIN_NEWS_AMOUNT, |ni| {
        let age = i32::from(news_type_data(ni.r#type).age);
        now.wrapping_sub(age.wrapping_mul(timeout)) > ni.economy_date.base()
    });
}

/// `ChangeVehicleNews`: report a change in vehicle IDs (due to autoreplace) to affected vehicle
/// news.
///
/// Viewports of currently displayed news are changed via `ChangeVehicleViewports`.
pub(crate) fn change_vehicle_news(_from_index: VehicleID, to_index: VehicleID) {
    with_news_mut(|q| {
        let mut changed = false;
        for entry in &mut q.items {
            // In the pinned original, `ChangeObject(NewsReference reference, ...)` takes
            // `reference` by value, so neither `ref1` nor `ref2` is updated (deferred-improvement
            // #1744). Only items that already refer to `to_index` have parameter 0 replaced.
            if entry.item.flags.test(NewsFlag::VehicleParam0)
                && entry.item.ref1 == NewsReference::Vehicle(to_index)
            {
                entry.item.headline = entry
                    .item
                    .headline
                    .replace_param(0, StringParameterData::Integer(to_index.base().into()));
                changed = true;
            }
        }
        if changed {
            q.publish_survey_snapshot();
        }
    });
}

/// `NewsLoop`: clean old items on economy-month change and advance the ticker and newspaper.
pub(crate) fn news_loop() {
    // no news item yet
    if news_is_empty() {
        return;
    }

    let month = economy_month();
    if with_news(|q| q.last_clean_month) != month {
        remove_old_news_items();
        with_news_mut(|q| q.last_clean_month = month);
    }

    if ready_for_next_ticker_item() {
        move_to_next_ticker_item();
    }
    if ready_for_next_news_item() {
        move_to_next_news_item();
    }
}

/// `ShowNewsMessage`: do a forced show of a specific message.
pub fn show_news_message(ni: Option<NewsId>) {
    native_assert!(!news_is_empty());

    // Delete the news window
    close_window_by_id(
        WindowClass::WC_NEWS_WINDOW,
        WindowNumber::from_base(0),
        true,
        0,
    );

    // setup forced news item
    let show = with_news_mut(|q| {
        q.forced_news = ni;
        q.forced_news
            .and_then(|id| q.get(id).map(|item| (id, item.r#type, item.style)))
    });

    if let Some((id, r#type, style)) = show {
        close_window_by_id(
            WindowClass::WC_NEWS_WINDOW,
            WindowNumber::from_base(0),
            true,
            0,
        );
        show_newspaper(id, r#type, style);
    }
}

/// `ShowLastNewsMessage`: show previous news item.
pub fn show_last_news_message() {
    if news_is_empty() {
        return;
    }

    let has_news_window =
        find_window_by_id(WindowClass::WC_NEWS_WINDOW, WindowNumber::from_base(0)).is_some();

    let target = with_news(|q| {
        let mut ni = if q.forced_news.is_none() {
            // Not forced any news yet, show the current one, unless a news window is
            // open (which can only be the current one), then show the previous item
            if q.current_news.is_none() {
                // No news were shown yet resp. the last shown one was already deleted.
                // Treat this as if _forced_news reached the oldest news; so, wrap around and
                // start anew with the latest.
                q.begin()
            } else if !has_news_window || q.next(q.current_news).is_none() {
                q.current_news
            } else {
                q.next(q.current_news)
            }
        } else if q.next(q.forced_news).is_none() {
            // We have reached the oldest news, start anew with the latest
            q.begin()
        } else {
            // 'Scrolling' through news history show each one in turn
            q.next(q.forced_news)
        };

        let mut wrap = false;
        loop {
            if let Some(id) = ni
                && let Some(item) = q.get(id)
                && news_type_data(item.r#type).get_display() != NewsDisplay::Off
            {
                return Some(id);
            }

            ni = q.next(ni);
            if ni.is_none() {
                if wrap {
                    return None;
                }
                // We have reached the oldest news, start anew with the latest
                ni = q.begin();
                wrap = true;
            }
        }
    });

    if let Some(id) = target {
        show_news_message(Some(id));
    }
}

#[cfg(test)]
mod tests;
