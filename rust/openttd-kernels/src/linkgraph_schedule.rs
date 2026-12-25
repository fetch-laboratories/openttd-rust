/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `linkgraphschedule.h` and `linkgraphschedule.cpp`: definition of link graph schedule used
//! for cargo distribution.
//!
//! Safety contract: every entry but the worker's holds the game-state mutex, which serializes
//! the two queues. A queue borrow ends before any call outside this module. The worker's entry,
//! [`run`], touches only its own job, through the job's members, and immutable tables. The
//! table's pointers name the process-lifetime tables and pool members C++ binds, and each queued
//! pointer names a live record, except between the
//! `LGRS` chunk's load and its pointer fixing, which read and write the queues in place
//! ([`instance`]) and leave reference numbers in them meanwhile.
use crate::framerate_type::{PerformanceElement, PerformanceMeasurer};
use crate::game_state::GameState;
use crate::linkgraph::{
    job::{self, JOB_POOL, LinkGraphJob as Job},
    live::{self, LinkGraph as Graph},
};
use crate::openttd::PauseMode;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::LinkGraphSettings;
use crate::thread::start_new_thread;
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use crate::witness;
use std::{collections::VecDeque, mem::MaybeUninit};

crate::abi::service_table! {
    fn abi_service_table;
    /// `LinkGraphSchedule::services`: what the scheduler reaches of C++.
    "OpenTTDScheduleServices" ["linkgraph_schedule"] => pub struct Services {
        /// The live link graphs' table.
        pub(crate) graphs: *const live::Services = &crate::test_tables::LINK_GRAPHS,
        /// `SetCurrentThreadName(name)`, then `CrashLog::InitThread()`: `StartNewThread`'s first
        /// statements on the new thread. Growth record: the platform's thread leaves, which
        /// retire with #1523.
        pub(crate) init_thread: extern "C" fn(crate::services::ByteSpan),
        /// `GetSaveLoadFromSettingTable(_linkgraph_settings, saveloads)` into a vector the leaf
        /// builds on its first call and keeps: the span of the settings rows of
        /// `GetLinkGraphJobDesc`. Growth record: retires with the settings tables' owner (#1321).
        pub(crate) linkgraph_settings: extern "C" fn(*mut crate::saveload::descriptor::Table),
        /// The station link table.
        pub(crate) links: *const crate::station_service::Links = &crate::test_tables::STATION_LINKS,
        /// The shared table.
        pub(crate) shared: &'static crate::services::Services = &crate::test_tables::SHARED,
        /// The station table.
        pub(crate) stations: *const crate::station_service::World = &crate::test_tables::STATION_WORLD,
    }
}
impl Services {
    /// The live link graphs' table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn graphs(&self) -> &live::Services {
        // SAFETY: The module's contract: C++ binds the process-lifetime table.
        unsafe { &*self.graphs }
    }
    /// The settings rows of `GetLinkGraphJobDesc`, as the native settings table holds them.
    pub(crate) fn linkgraph_settings(&self) -> crate::saveload::descriptor::Table {
        let mut table = crate::saveload::descriptor::Table {
            data: std::ptr::null(),
            count: 0,
        };
        (self.linkgraph_settings)(&raw mut table);
        table
    }
    /// `_settings_game.linkgraph`, copied.
    #[expect(unsafe_code, reason = "reads the live setting C++ binds")]
    pub(crate) fn settings_game_linkgraph(&self) -> LinkGraphSettings {
        // SAFETY: The module's contract: the shared table's settings are live.
        unsafe { self.shared.settings().linkgraph.read() }
    }
}

/// `LinkGraphSchedule::schedule` and `running`.
pub(crate) struct State {
    /// Queue for new jobs.
    pub(crate) schedule: VecDeque<*mut Graph>,
    /// Currently running jobs.
    pub(crate) running: VecDeque<*mut Job>,
}
/// `LinkGraphSchedule::instance`. Link graph job workers never access these queues.
static STATE: GameState<State> = GameState::new(State {
    schedule: VecDeque::new(),
    running: VecDeque::new(),
});
/// `LinkGraphSchedule::instance`'s queues, for the LGRS chunk, which reads and writes them in
/// place between the codec's calls and calls nothing that reaches this module meanwhile.
pub(crate) fn instance() -> *mut State {
    STATE.get()
}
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
#[expect(unsafe_code, reason = "reads the live graph pool C++ binds")]
pub(crate) fn queue(s: &Services, lg: *mut Graph) {
    // SAFETY: The module's contract: a live graph and the live pool.
    native_assert!(unsafe { s.graphs().pool().get((*lg).index) } == lg);
    access(|q| q.schedule.push_back(lg));
    witness::hit(witness::SCHEDULE_QUEUE);
}

/// `LinkGraphSchedule::Dequeue`: remove a link graph from the execution queue.
/// `lg` is the link graph to be removed.
pub(crate) fn dequeue(lg: *mut Graph) {
    access(|q| q.schedule.retain(|&g| g != lg));
}

/// What a worker receives: its job, and the shared table, whose map it observes.
struct Worker {
    job: *mut Job,
    shared: &'static crate::services::Services,
}
// SAFETY: The module's contract: between spawn and join the worker reaches its job as the job's
// module allows, and the shared table is immutable.
#[expect(unsafe_code, reason = "moves the worker's job to its thread")]
unsafe impl Send for Worker {}
impl Worker {
    /// `LinkGraphSchedule::Run` of the worker's job.
    fn run(self) {
        run(self.shared, self.job);
    }
}

/// `LinkGraphJob::SpawnThread`: spawn a thread if possible and run the link graph job in the
/// thread. If that's not possible run the job right now in the current thread.
fn spawn_thread(s: &Services, job: *mut Job) {
    let worker = Worker {
        job,
        shared: s.shared,
    };
    if let Some(thread) = start_new_thread(s.init_thread, "ottd:linkgraph", move || worker.run()) {
        Job::set_thread(job, thread);
    } else {
        /* Of course this will hang a bit.
         * On the other hand, if you want to play games which make this hang noticeably
         * on a platform without threads then you'll probably get other problems first.
         * OK:
         * If someone comes and tells me that this hangs for them, I'll implement a
         * smaller grained "Step" method for all handlers and add some more ticks where
         * "Step" is called. No problem in principle. */
        run(s.shared, job);
    }
}

/// `LinkGraphSchedule::Run`, on the worker or as [`spawn_thread`]'s fallback. The handlers' abort test comes first, so that a job `Clear`
/// aborted reads nothing more; then the worker observes the cargo's classes and the map's
/// dimensions and runs the handlers over its job.
#[expect(unsafe_code, reason = "runs the job's worker")]
fn run(shared: &crate::services::Services, job: *mut Job) {
    if Job::is_job_aborted(job) {
        return;
    }
    let cargo = Job::cargo(job);
    let classes = crate::cargotype::cargo_spec_get(cargo).classes();
    let (map_max_x, map_max_y) = crate::map::worker_dimensions(shared);
    // SAFETY: The module's contract: `job` is live from its spawn to its join.
    unsafe { job::run(job, classes, map_max_x, map_max_y) };
}

/// `LinkGraphSchedule::SpawnNext`: start the next job in the schedule.
#[expect(unsafe_code, reason = "reads queued live graphs and their pool")]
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
    // SAFETY: As in `queue`.
    native_assert!(unsafe { s.graphs().pool().get((*next).index) } == next);
    access(|q| q.schedule.pop_front());
    if JOB_POOL.can_allocate(1) {
        let job = JOB_POOL.allocate(s.shared, |index| {
            // SAFETY: The module's contract: a live graph, which the constructor only copies.
            Job::new(index, unsafe { &*next }, s.settings_game_linkgraph())
        });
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

/// `delete job`: `LinkGraphJob::~LinkGraphJob`, which joins the job's thread and applies its
/// flows, then the release of its slot.
#[expect(unsafe_code, reason = "joins, publishes and frees a live job")]
fn delete_job(s: &Services, job: *mut Job) {
    Job::join_thread(job);
    // SAFETY: The module's contract: the station tables live for the process, and the joined
    // job is live, off the queue and private to this thread until its deletion.
    unsafe {
        crate::cargo_flow::link_graph_job_destruct(&*s.links, &*s.stations, job);
        JOB_POOL.delete(job);
    }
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
    delete_job(s, next); // implicitly joins the thread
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
pub(crate) fn spawn_all(s: &Services) {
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
#[expect(unsafe_code, reason = "walks the live graph pool C++ binds")]
pub(crate) fn shift_dates(s: &Services, interval: EconomyDate) {
    // SAFETY: The module's contract: the live pool; shifting a graph's dates calls nothing
    // that grows or resets it.
    for (_, _, lg) in unsafe { s.graphs().pool().iter() } {
        // SAFETY: As above; the pooled graph is live and nothing else borrows it.
        unsafe { &mut *lg }.shift_dates(interval);
    }
    for lgj in JOB_POOL.iter() {
        Job::shift_join_date(lgj, interval);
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
pub(crate) fn after_load_link_graph_pause_control() {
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
#[cfg(test)]
mod evidence_tests;
