/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `linkgraphschedule.h` and `linkgraphschedule.cpp`: definition of link graph schedule used
//! for cargo distribution.
//!
//! Safety contract: every entry but the worker's holds the game-state mutex, which serializes
//! the two queues. A queue borrow ends before any call into C++, since `destroy_job` reenters
//! `queue` and `dequeue`. The worker's entry, [`run`], touches only its own job, through the
//! job's members, and immutable tables. The table's pointers name the process-lifetime tables
//! and pool members C++ binds, and each queued pointer names a live record.
use crate::cargotype::CargoClasses;
use crate::framerate_type::{PerformanceElement, PerformanceMeasurer};
use crate::game_state::GameState;
use crate::linkgraph::{
    job::{self, LinkGraphJob as Job},
    live::{self, LinkGraph as Graph},
};
use crate::linkgraph_type::LinkGraphID;
use crate::openttd::PauseMode;
use crate::pool::PoolCore;
use crate::services_assert::{assert_with, not_reached};
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use crate::witness;
use std::{collections::VecDeque, mem::MaybeUninit};

/// The two queues as the LGRS chunk's native staging copies them.
#[repr(C)]
struct Queues {
    schedule: *const *mut Graph,
    schedule_len: usize,
    running: *const *mut Job,
    running_len: usize,
}
/// `LinkGraphSchedule::services`: what the scheduler reaches of C++.
#[repr(C)]
pub(crate) struct Services {
    /// The cargo registry table, immutable after setup, for the worker's `CargoSpec::Get`.
    cargo: *const crate::cargo_registry::Services,
    /// `delete next`, which implicitly joins the job's thread.
    destroy_job: extern "C" fn(*mut Job),
    /// The live link graphs' table.
    graphs: *const live::Services,
    /// `_link_graph_job_pool.owner`.
    job_pool: *const *mut PoolCore,
    /// `new LinkGraphJob(*next)`.
    new_job: extern "C" fn(*const Graph) -> *mut Job,
    /// The shared table.
    shared: &'static crate::services::Services,
    /// `StartNewThread(&this->thread, "ottd:linkgraph", &LinkGraphSchedule::Run, this)`.
    start_thread: extern "C" fn(*mut Job) -> bool,
}
/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    cargo: std::ptr::null(),
    destroy_job: crate::test_tables::unreachable1,
    graphs: std::ptr::null(),
    job_pool: std::ptr::null(),
    new_job: crate::test_tables::unreachable1,
    shared: &crate::test_tables::SHARED,
    start_thread: crate::test_tables::unreachable1,
};
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScheduleServices" ["linkgraph_schedule"] => Services {
        cargo,
        destroy_job,
        graphs,
        job_pool,
        new_job,
        shared,
        start_thread,
    };
    "OpenTTDScheduleQueues" ["linkgraph_schedule"] => Queues { schedule, schedule_len, running, running_len };

}
impl Services {
    /// The live link graphs' table.
    #[allow(unsafe_code, reason = "the process-lifetime table C++ binds")]
    fn graphs(&self) -> &live::Services {
        // SAFETY: The module's contract: C++ binds the process-lifetime table.
        unsafe { &*self.graphs }
    }
    /// The link graph job pool's owner.
    #[allow(unsafe_code, reason = "the pool member C++ binds")]
    fn job_pool(&self) -> *mut PoolCore {
        // SAFETY: The module's contract: the binding is the pool's stable owner member.
        unsafe { *self.job_pool }
    }
}

/// `LinkGraphSchedule::schedule` and `running`.
struct State {
    /// Queue for new jobs.
    schedule: VecDeque<*mut Graph>,
    /// Currently running jobs.
    running: VecDeque<*mut Job>,
}
/// `LinkGraphSchedule::instance`. Link graph job workers never access these queues.
static STATE: GameState<State> = GameState::new(State {
    schedule: VecDeque::new(),
    running: VecDeque::new(),
});
/// Borrow the queues for `f`, which calls nothing outside this module.
#[allow(unsafe_code, reason = "the queues the game-state mutex serializes")]
fn access<T>(f: impl FnOnce(&mut State) -> T) -> T {
    // SAFETY: The module's contract; no callback or reentry occurs inside `f`.
    unsafe { f(&mut *STATE.get()) }
}
/// `LinkGraphSchedule::SPAWN_JOIN_TICK`: tick when jobs are spawned or joined every day.
/// This is a tick where not much else is happening, so a small lag might go unnoticed.
const SPAWN_JOIN_TICK: u32 = 21;

/// `LinkGraphSchedule::Queue`: queue a link graph for execution.
/// `lg` is the link graph to be queued.
#[allow(unsafe_code, reason = "reads the live graph pool C++ binds")]
pub(crate) fn queue(s: &Services, lg: *mut Graph) {
    let graphs = s.graphs();
    // SAFETY: The module's contract: a live graph and the live pool.
    assert_with(|| unsafe { graphs.pool().get(LinkGraphID::from_base((graphs.index)(lg))) } == lg);
    access(|q| q.schedule.push_back(lg));
    witness::hit(witness::SCHEDULE_QUEUE);
}

/// `LinkGraphSchedule::Dequeue`: remove a link graph from the execution queue.
/// `lg` is the link graph to be removed.
pub(crate) fn dequeue(lg: *mut Graph) {
    access(|q| q.schedule.retain(|&g| g != lg));
}

/// `LinkGraphJob::SpawnThread`: spawn a thread if possible and run the link graph job in the
/// thread. If that's not possible run the job right now in the current thread.
fn spawn_thread(s: &Services, job: *mut Job) {
    if !(s.start_thread)(job) {
        /* Of course this will hang a bit.
         * On the other hand, if you want to play games which make this hang noticeably
         * on a platform without threads then you'll probably get other problems first.
         * OK:
         * If someone comes and tells me that this hangs for them, I'll implement a
         * smaller grained "Step" method for all handlers and add some more ticks where
         * "Step" is called. No problem in principle. */
        run(s, job);
    }
}

/// `LinkGraphSchedule::Run`'s entry on the worker: the native thread's start function and
/// [`spawn_thread`]'s fallback. The handlers' abort test comes first, so that a job `Clear`
/// aborted reads nothing more; then the worker observes the cargo's classes and the map's
/// dimensions and runs the handlers over its job.
#[allow(
    unsafe_code,
    reason = "reads the immutable cargo table and runs the job's worker"
)]
pub(crate) fn run(s: &Services, job: *mut Job) {
    if Job::is_job_aborted(job) {
        return;
    }
    let cargo = Job::cargo(job);
    // SAFETY: The module's contract: the process-lifetime cargo table, which the worker reads
    // without the registry's mutable state.
    let classes = crate::cargotype::cargo_spec_get(unsafe { &*s.cargo }, cargo)
        .classes()
        .base();
    // SAFETY: The module's contract: `job` is live from its spawn to its join.
    unsafe {
        job::run(
            job,
            CargoClasses::from_base(classes),
            (s.shared.map_max_x)(),
            (s.shared.map_max_y)(),
        );
    }
}

/// `LinkGraphSchedule::SpawnNext`: start the next job in the schedule.
#[allow(
    unsafe_code,
    reason = "reads queued live graphs and the pools C++ binds"
)]
fn spawn_next(s: &Services) {
    let Some(mut next) = access(|q| q.schedule.front().copied()) else {
        return;
    };
    let first = next;
    // SAFETY: The module's contract: queued graphs are live.
    while unsafe { (*next).size() }.base() < 2 {
        next = access(|q| {
            q.schedule.rotate_left(1);
            q.schedule[0]
        });
        witness::hit(witness::SCHEDULE_ROTATE);
        if next == first {
            return;
        }
    }
    let graphs = s.graphs();
    // SAFETY: As in `queue`.
    assert_with(|| unsafe { graphs.pool().get(LinkGraphID::from_base((graphs.index)(next))) } == next);
    access(|q| q.schedule.pop_front());
    // SAFETY: The module's contract: the job pool's live owner.
    if unsafe { PoolCore::can_allocate(s.job_pool(), 1) } {
        let job = (s.new_job)(next);
        spawn_thread(s, job);
        access(|q| q.running.push_back(job));
        witness::hit(witness::SCHEDULE_SPAWN);
    } else {
        not_reached();
    }
}

/// `LinkGraphSchedule::IsJoinWithUnfinishedJobDue`: check if the next job is supposed to be
/// finished, but has not yet completed. Returns true if job should be finished by now but is
/// still running, false if not.
fn is_join_with_unfinished_job_due() -> bool {
    let Some(next) = access(|q| q.running.front().copied()) else {
        return false;
    };
    Job::is_scheduled_to_be_joined(next) && !Job::is_job_completed(next)
}

/// `LinkGraphSchedule::JoinNext`: join the next finished job, if available.
fn join_next(s: &Services) {
    let Some(next) = access(|q| q.running.front().copied()) else {
        return;
    };
    if !Job::is_scheduled_to_be_joined(next) {
        return;
    }
    access(|q| q.running.pop_front());
    let id = Job::link_graph_index(next);
    (s.destroy_job)(next); // implicitly joins the thread
    let lg = s.graphs().get(id);
    if !lg.is_null() {
        dequeue(lg); // Dequeue to avoid double-queueing recycled IDs.
        queue(s, lg);
        witness::hit(witness::SCHEDULE_REQUEUE);
    }
    witness::hit(witness::SCHEDULE_JOIN);
}

/// `LinkGraphSchedule::SpawnAll`: start all threads in the running list. This is only useful
/// for save/load. Usually threads are started when the job is created.
fn spawn_all(s: &Services) {
    let mut i = 0;
    while let Some(job) = access(|q| q.running.get(i).copied()) {
        spawn_thread(s, job);
        witness::hit(witness::SCHEDULE_RELOAD_JOB);
        i += 1;
    }
}

/// `LinkGraphSchedule::Clear`: clear all link graphs and jobs from the schedule.
fn clear() {
    let mut i = 0;
    while let Some(job) = access(|q| q.running.get(i).copied()) {
        Job::abort_job(job);
        i += 1;
    }
    access(|q| {
        q.running.clear();
        q.schedule.clear();
    });
}

/// `LinkGraphSchedule::ShiftDates`: shift all dates (join dates and edge annotations) of link
/// graphs and link graph jobs by the number of days given. `interval` is the number of days
/// to be added or subtracted.
#[allow(unsafe_code, reason = "walks the live graph and job pools C++ binds")]
pub(crate) fn shift_dates(s: &Services, interval: EconomyDate) {
    let graphs = s.graphs().pool();
    let mut index = 0;
    // SAFETY: The module's contract: the live pool; shifting a graph's dates calls nothing
    // that grows or resets it.
    while let Some((lg_index, _, lg)) = unsafe { graphs.next_item(index) } {
        // SAFETY: As above; the pooled graph is live and nothing else borrows it.
        unsafe { &mut *lg }.shift_dates(interval);
        index = lg_index + 1;
    }
    // SAFETY: The module's contract: the job pool's live owner.
    let jobs = unsafe { job::Pool::from_descriptor(PoolCore::descriptor(s.job_pool())) };
    index = 0;
    // SAFETY: As for the graphs; shifting a join date calls nothing.
    while let Some((lgj_index, _, lgj)) = unsafe { jobs.next_item(index) } {
        Job::shift_join_date(lgj, interval);
        index = lgj_index + 1;
    }
}

/// `recalc_interval / EconomyTime::SECONDS_PER_DAY`, as both tick entries compute it from
/// `_settings_game.linkgraph`.
#[allow(unsafe_code, reason = "reads the live setting C++ binds")]
fn recalc_interval_days(s: &Services) -> i32 {
    // SAFETY: The module's contract: the shared table's settings are live.
    i32::from(unsafe { s.shared.settings().recalc_interval.read() }) / EconomyTime::SECONDS_PER_DAY
}

/// `StateGameLoop_LinkGraphPauseControl`: pause the game if in 2
/// `TimerGameEconomy::date_fract` ticks, we would do a join with the next link graph job, but
/// it is still running. The check is done 2 `TimerGameEconomy::date_fract` ticks early
/// instead of 1, as in multiplayer calls to `DoCommandP` are executed after a delay of 1
/// `TimerGameEconomy::date_fract` tick. If we previously paused, unpause if the job is now
/// ready to be joined with.
pub(crate) fn state_game_loop_link_graph_pause_control(s: &Services) {
    let pause_mode = crate::session::pause_mode();
    if pause_mode.test(PauseMode::LinkGraph) {
        /* We are paused waiting on a job, check the job every tick. */
        if !is_join_with_unfinished_job_due() {
            crate::command_post::pause(s.shared, PauseMode::LinkGraph, false);
        }
    } else if pause_mode.none()
        && u32::from(economy_date_fract()) == SPAWN_JOIN_TICK - 2
        && economy_date().base() % recalc_interval_days(s) == recalc_interval_days(s) / 2
        && is_join_with_unfinished_job_due()
    {
        /* Perform check two TimerGameEconomy::date_fract ticks before we would join, to make
         * sure it also works in multiplayer. */
        crate::command_post::pause(s.shared, PauseMode::LinkGraph, true);
        witness::hit(witness::SCHEDULE_PAUSE);
    }
}

/// `AfterLoad_LinkGraphPauseControl`: pause the game on load if we would do a join with the
/// next link graph job, but it is still running, and it would not be caught by a call to
/// `StateGameLoop_LinkGraphPauseControl()`.
fn after_load_link_graph_pause_control() {
    if is_join_with_unfinished_job_due() {
        let mut pause_mode = crate::session::pause_mode();
        pause_mode.set(PauseMode::LinkGraph);
        crate::session::set_pause_mode(pause_mode);
    }
}

/// `OnTick_LinkGraph`: spawn or join a link graph job or compress a link graph if any link
/// graph is due to do so.
#[allow(unsafe_code, reason = "the game loop's framerate statements")]
pub(crate) fn on_tick_link_graph(s: &Services, company: &crate::company::Services) {
    if u32::from(economy_date_fract()) != SPAWN_JOIN_TICK {
        return;
    }
    let offset = EconomyDate::from_base(economy_date().base() % recalc_interval_days(s));
    if offset == 0 {
        spawn_next(s);
    } else if offset == recalc_interval_days(s) / 2 {
        if !(company.finance.networking)() || (company.network_server)() {
            // SAFETY: The game loop's statement, serialized by the game-state mutex.
            unsafe {
                PerformanceMeasurer::set_inactive(PerformanceElement::PFE_GL_LINKGRAPH);
            };
            join_next(s);
        } else {
            let mut storage = MaybeUninit::uninit();
            // SAFETY: As above; the guard drops at the end of this block.
            let _framerate = unsafe {
                PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_GL_LINKGRAPH)
            };
            join_next(s);
        }
    }
}

/// [`run`] as the native thread's start function.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_run(s: &Services, job: *mut Job) {
    run(s, job);
}
/// [`queue`] for the station lifecycle console fixture.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_queue(s: &Services, lg: *mut Graph) {
    queue(s, lg);
}
/// [`spawn_all`] for `LinkGraphSchedule::SpawnAll`.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_spawn_all(s: &Services) {
    spawn_all(s);
}
/// [`clear`] for `LinkGraphSchedule::Clear`.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_clear() {
    clear();
}
/// [`shift_dates`] for `LinkGraphSchedule::ShiftDates`.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_shift(s: &Services, interval: i32) {
    shift_dates(s, EconomyDate::from_base(interval));
}
/// [`after_load_link_graph_pause_control`] for `AfterLoad_LinkGraphPauseControl`.
#[allow(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_schedule_after_load() {
    after_load_link_graph_pause_control();
}
/// The queues for the LGRS chunk's save; the spans live until the next queue mutation.
///
/// # Safety
/// `out` is writable.
#[allow(unsafe_code, reason = "writes the native staging's output")]
#[unsafe(no_mangle)]
unsafe extern "C" fn openttd_rust_schedule_export(out: *mut Queues) {
    let queues = access(|q| Queues {
        schedule: q.schedule.make_contiguous().as_ptr(),
        schedule_len: q.schedule.len(),
        running: q.running.make_contiguous().as_ptr(),
        running_len: q.running.len(),
    });
    // SAFETY: This function's contract; the native caller copies the spans before mutation.
    unsafe {
        out.write(queues);
    }
}
/// The queues the LGRS chunk's load stages.
///
/// # Safety
/// Each non-empty span of `input` is readable.
#[allow(unsafe_code, reason = "reads the native staging's spans")]
#[unsafe(no_mangle)]
unsafe extern "C" fn openttd_rust_schedule_import(input: &Queues) {
    // SAFETY: This function's contract: the native staging provides live arrays (empty spans
    // are skipped).
    access(|q| unsafe {
        q.schedule.clear();
        q.running.clear();
        if input.schedule_len != 0 {
            q.schedule.extend(std::slice::from_raw_parts(
                input.schedule,
                input.schedule_len,
            ));
        }
        if input.running_len != 0 {
            q.running
                .extend(std::slice::from_raw_parts(input.running, input.running_len));
        }
    });
    witness::hit(witness::SCHEDULE_IMPORT);
}
#[cfg(test)]
mod evidence_tests;
