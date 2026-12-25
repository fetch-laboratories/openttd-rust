/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Profiling of `NewGRF` action 2 handling (`newgrf_profiling.h`, `newgrf_profiling.cpp`).
//!
//! The profilers are game state: the game-state mutex serializes them. A console command adds and
//! removes them and `InitializeGame` clears them, never while a sprite group resolves, so a
//! profiler's place in the list names it for a whole resolution. No borrow of the list spans a
//! call out of this module. A selected file is live, as the original's pointers to it require.

use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEBUG, CC_ERROR};
use crate::debug::{Bytes, format};
use crate::fileio_func::{fio_fopen_file, fios_get_screenshot_dir};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::local_time::LocalTime;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, Services, result_sprite};
use std::time::{SystemTime, UNIX_EPOCH};

/// `NewGRFProfiler::Call`: measurement of a single sprite group resolution
#[derive(Clone, Copy)]
struct Call {
    /// Pseudo-sprite index in GRF file
    root_sprite: u32,
    /// Local ID of item being resolved for
    item: u32,
    /// Result of callback
    result: u32,
    /// Sub-calls to other sprite groups
    subs: u32,
    /// Time taken for resolution (microseconds)
    time: u32,
    /// Game tick
    tick: u64,
    /// Callback ID
    cb: CallbackID,
    /// GRF feature being resolved for
    feat: GrfSpecFeature,
}

/// `NewGRFProfiler`: callback profiler for `NewGRF` development
pub(crate) struct NewGRFProfiler {
    /// Which GRF is being profiled
    grffile: *const GRFFile,
    /// Is this profiler collecting data
    active: bool,
    /// Tick number this profiler was started on
    start_tick: u64,
    /// Data for current call in progress
    cur_call: Call,
    /// All calls collected so far
    calls: Vec<Call>,
}

/// `_newgrf_profilers`.
static NEWGRF_PROFILERS: GameState<Vec<NewGRFProfiler>> = GameState::new(Vec::new());

/// Use `_newgrf_profilers` in place; `use_list` calls nothing outside this module.
#[expect(unsafe_code, reason = "a borrow of the serialized list")]
fn with_profilers<R>(use_list: impl FnOnce(&mut Vec<NewGRFProfiler>) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `use_list`.
    use_list(unsafe { &mut *NEWGRF_PROFILERS.get() })
}

/// `TimerGameTick::counter`.
fn tick_counter() -> u64 {
    (crate::console::services().shared().tick_counter)()
}

/// The microseconds since the epoch, in the 32 bits the original keeps of them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's (uint32_t) of the count of microseconds"
)]
fn microseconds() -> u32 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_micros() as u32)
}

/// The handle of a file the profiler knows, which is live by the module's contract.
#[expect(unsafe_code, reason = "names a live file")]
pub(crate) fn grf_file(grffile: *const GRFFile) -> GRFFileRef<'static> {
    // SAFETY: The module's contract.
    unsafe { GRFFileRef::of(crate::console::services().shared(), grffile) }
}

/// `GRFFile::grfid` as the profiler prints it: `std::byteswap(grffile->grfid)`.
pub(crate) fn printed_grfid(grffile: *const GRFFile) -> u32 {
    grf_file(grffile).grfid().swap_bytes()
}

/// The place in the list of the active profiler of `grffile`, if there is one.
#[inline]
pub(crate) fn active_profiler(grffile: *const GRFFile) -> Option<usize> {
    with_profilers(|profilers| {
        let profiler = profilers.iter().position(|pr| pr.grffile == grffile)?;
        profilers[profiler].active.then_some(profiler)
    })
}

/// `NewGRFProfiler::BeginResolve`: capture the start of a sprite group resolution. `resolver` is
/// data about sprite group being resolved.
///
/// # Safety
/// `resolver` is a live record whose scopes are bound and whose root group is live.
#[expect(unsafe_code, reason = "loads from the live record and its root group")]
pub(crate) unsafe fn begin_resolve(profiler: usize, s: &Services, resolver: *const ResolverObject) {
    // SAFETY: This function's contract.
    let call = unsafe {
        Call {
            root_sprite: (*(*resolver).root_spritegroup).nfo_line,
            subs: 0,
            time: microseconds(),
            tick: tick_counter(),
            cb: (*resolver).callback,
            feat: ResolverObject::get_feature(s, resolver),
            item: ResolverObject::get_debug_id(s, resolver),
            result: 0,
        }
    };
    with_profilers(|profilers| profilers[profiler].cur_call = call);
}

/// `NewGRFProfiler::EndResolve`: capture the completion of a sprite group resolution.
///
/// # Safety
/// The group of `result` is null or live.
#[expect(unsafe_code, reason = "a load from the live group of the result")]
pub(crate) unsafe fn end_resolve(profiler: usize, result: ResolverResult) {
    let now = microseconds();
    let result = match result {
        ResolverResult::CallbackResult(cb_result) => u32::from(cb_result),
        ResolverResult::ResultSpriteGroup(group) if !group.is_null() => {
            (crate::console::services().sprite_local_id)(result_sprite(group))
        }
        ResolverResult::TileLayoutSpriteGroup(group)
        | ResolverResult::IndustryProductionSpriteGroup(group)
            if !group.is_null() =>
        {
            // SAFETY: This function's contract.
            unsafe { (*group).nfo_line }
        }
        // `std::monostate`, or no group.
        _ => 0,
    };
    with_profilers(|profilers| {
        let pr = &mut profilers[profiler];
        pr.cur_call.time = now.wrapping_sub(pr.cur_call.time);
        pr.cur_call.result = result;
        pr.calls.push(pr.cur_call);
    });
}

/// `NewGRFProfiler::RecursiveResolve`: capture a recursive sprite group resolution.
pub(crate) fn recursive_resolve(profiler: usize) {
    with_profilers(|profilers| {
        let subs = &mut profilers[profiler].cur_call.subs;
        *subs = subs.wrapping_add(1);
    });
}

impl NewGRFProfiler {
    /// `NewGRFProfiler(grffile)`: create profiler object. `grffile` is the GRF file to collect
    /// profiling data on.
    const fn new(grffile: *const GRFFile) -> Self {
        Self {
            grffile,
            active: false,
            start_tick: 0,
            cur_call: Call {
                root_sprite: 0,
                item: 0,
                result: 0,
                subs: 0,
                time: 0,
                tick: 0,
                cb: CallbackID::CBID_NO_CALLBACK,
                feat: GrfSpecFeature::GSF_TRAINS,
            },
            calls: Vec::new(),
        }
    }

    /// `NewGRFProfiler::Start`, at the tick `counter`.
    fn start(&mut self, counter: u64) {
        self.abort();
        self.active = true;
        self.start_tick = counter;
    }

    /// `NewGRFProfiler::Abort`.
    fn abort(&mut self) {
        self.active = false;
        self.calls.clear();
    }
}

/// `NewGRFProfiler::GetOutputFilename`: get name of the file that will be written.
fn get_output_filename(grffile: *const GRFFile) -> Vec<u8> {
    format(format_args!(
        "{}grfprofile-{}-{:08X}.csv",
        Bytes(fios_get_screenshot_dir()),
        LocalTime::now().compact(),
        printed_grfid(grffile)
    ))
}

/// `NewGRFProfiler::Finish` of an active profiler that gives up its file and its calls.
fn finish(grffile: *const GRFFile, calls: &[Call]) -> u32 {
    if calls.is_empty() {
        iconsole_print!(
            CC_DEBUG,
            "Finished profile of NewGRF [{:08X}], no events collected, not writing a file.",
            printed_grfid(grffile)
        );
        return 0;
    }

    let filename = get_output_filename(grffile);
    iconsole_print!(
        CC_DEBUG,
        "Finished profile of NewGRF [{:08X}], writing {} events to '{}'.",
        printed_grfid(grffile),
        calls.len(),
        Bytes(&filename)
    );

    let mut total_microseconds: u32 = 0;

    if let Some(mut f) = fio_fopen_file(&filename, b"wt", Subdirectory::NO_DIRECTORY, None) {
        f.write(b"Tick,Sprite,Feature,Item,CallbackID,Microseconds,Depth,Result\n");
        for c in calls {
            f.write(&format(format_args!(
                "{},{},0x{:X},{},0x{:X},{},{},{}\n",
                c.tick,
                c.root_sprite,
                c.feat.to_underlying(),
                c.item,
                c.cb.to_underlying(),
                c.time,
                c.subs,
                c.result
            )));
            total_microseconds = total_microseconds.wrapping_add(c.time);
        }
    } else {
        iconsole_print!(
            CC_ERROR,
            "Failed to open '{}' for writing.",
            Bytes(&filename)
        );
    }

    total_microseconds
}

/// `NewGRFProfiler::FinishAll`: complete the profiling sessions and write their data to files.
pub(crate) fn finish_all() -> u32 {
    abort_timer();

    let mut max_ticks: u64 = 0;
    let mut total_microseconds: u32 = 0;
    for index in 0..with_profilers(|profilers| profilers.len()) {
        let finished = with_profilers(|profilers| {
            let pr = &mut profilers[index];
            let calls = std::mem::take(&mut pr.calls);
            std::mem::take(&mut pr.active).then_some((pr.grffile, pr.start_tick, calls))
        });
        if let Some((grffile, start_tick, calls)) = finished {
            total_microseconds = total_microseconds.wrapping_add(finish(grffile, &calls));
            max_ticks = max_ticks.max(tick_counter().wrapping_sub(start_tick));
        }
    }

    if total_microseconds > 0 && max_ticks > 0 {
        iconsole_print!(
            CC_DEBUG,
            "Total NewGRF callback processing: {} microseconds over {} ticks.",
            total_microseconds,
            max_ticks
        );
    }

    total_microseconds
}

/// `NewGRFProfiler::StartTimer`: start the timeout timer that will finish all profiling sessions.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's static_cast<uint>(ticks)"
)]
pub(crate) fn start_timer(ticks: u64) {
    (crate::console::services().profiling_timeout_reset)(ticks as u32);
}

/// `NewGRFProfiler::AbortTimer`: abort the timeout timer, so the timer callback is never called.
pub(crate) fn abort_timer() {
    (crate::console::services().profiling_timeout_abort)();
}

/// Whether a file is selected, and whether its profiler is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    /// No profiler has the file.
    Unselected,
    /// A profiler has it and collects nothing.
    Selected,
    /// A profiler collects its calls.
    Active,
}

/// Whether `_newgrf_profilers` has a profiler of `grffile`.
pub(crate) fn selection(grffile: *const GRFFile) -> Selection {
    with_profilers(
        |profilers| match profilers.iter().find(|pr| pr.grffile == grffile) {
            None => Selection::Unselected,
            Some(pr) if pr.active => Selection::Active,
            Some(_) => Selection::Selected,
        },
    )
}

/// `_newgrf_profilers.emplace_back(grffile)`.
pub(crate) fn select(grffile: *const GRFFile) {
    with_profilers(|profilers| profilers.push(NewGRFProfiler::new(grffile)));
}

/// `_newgrf_profilers.erase(std::ranges::find(_newgrf_profilers, grffile, ...))`. The original
/// erases `end()` when the file is not selected, which removes the last profiler; an empty list
/// stays as it is.
pub(crate) fn unselect(grffile: *const GRFFile) {
    with_profilers(
        |profilers| match profilers.iter().position(|pr| pr.grffile == grffile) {
            Some(profiler) => drop(profilers.remove(profiler)),
            None => drop(profilers.pop()),
        },
    );
}

/// `_newgrf_profilers.clear()`.
pub(crate) fn clear() {
    with_profilers(Vec::clear);
}

/// `_newgrf_profilers.empty()`.
pub(crate) fn is_empty() -> bool {
    with_profilers(|profilers| profilers.is_empty())
}

/// Start every profiler that is not active, and return their files.
pub(crate) fn start_all() -> Vec<*const GRFFile> {
    let counter = tick_counter();
    with_profilers(|profilers| {
        let inactive = profilers.iter_mut().filter(|pr| !pr.active);
        inactive
            .map(|pr| {
                pr.start(counter);
                pr.grffile
            })
            .collect()
    })
}

/// Abort every profiler.
pub(crate) fn abort_all() {
    with_profilers(|profilers| profilers.iter_mut().for_each(NewGRFProfiler::abort));
}

/// `_newgrf_profilers.clear()` of `InitializeGame`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_newgrf_profilers_clear() {
    clear();
}

/// `NewGRFProfiler::FinishAll` for the timeout timer: check whether profiling is active and
/// should be finished.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_newgrf_profilers_finish_all() {
    finish_all();
}

#[cfg(test)]
mod tests {
    use super::{
        Selection, clear, end_resolve, is_empty, select, selection, unselect, with_profilers,
    };
    use crate::newgrf::GRFFile;
    use crate::newgrf_spritegroup::{NATIVE_GROUP, ResolverResult, SpriteGroup};

    /// `newgrf_profile unselect` of a file that is not selected takes the last selected one, and
    /// nothing from an empty list.
    #[test]
    fn unselecting_an_unselected_file_removes_the_last_profiler() {
        let file = |n: usize| std::ptr::without_provenance::<GRFFile>(n);
        clear();
        unselect(file(3));
        assert!(is_empty());
        select(file(1));
        select(file(2));
        unselect(file(3));
        assert_eq!(selection(file(1)), Selection::Selected);
        assert_eq!(selection(file(2)), Selection::Unselected);
    }

    /// The result that `EndResolve` records: a callback's result, the line of a tile layout or of
    /// an industry production group, and 0 for a failure or for no group.
    #[test]
    #[expect(unsafe_code, reason = "calls the unsafe function under test")]
    fn a_call_records_its_result() {
        let group = SpriteGroup {
            nfo_line: 3472,
            ..NATIVE_GROUP
        };
        let null = std::ptr::null();
        clear();
        select(std::ptr::without_provenance(1));
        for (result, recorded) in [
            (ResolverResult::CallbackResult(254), 254),
            (
                ResolverResult::TileLayoutSpriteGroup(&raw const group),
                3472,
            ),
            (
                ResolverResult::IndustryProductionSpriteGroup(&raw const group),
                3472,
            ),
            (ResolverResult::ResultSpriteGroup(null), 0),
            (ResolverResult::TileLayoutSpriteGroup(null), 0),
            (ResolverResult::Monostate, 0),
        ] {
            // SAFETY: `group` outlives the call.
            unsafe { end_resolve(0, result) };
            let last = with_profilers(|profilers| profilers[0].calls.pop());
            assert_eq!(last.map(|call| call.result), Some(recorded));
        }
    }
}
