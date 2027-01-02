/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Scheduler branches the deterministic save-play games cannot reach.
//!
//! `schedule-oracle.txt` holds the trace of the pinned original's `LinkGraphSchedule` bodies
//! in the game-free fixture `tools/simulation/linkgraph-schedule-reference.cpp`, which
//! `python3 tools/oracle-capture.py linkgraph_schedule` builds at its pinned commit and runs;
//! this test rebuilds the fixture's graph shells, their pool and the schedule services around the
//! production entries and job pool, and records the same trace entries, whose kinds the oracle
//! header lists.
//!
//! The scheduler makes, starts and deletes real jobs. [`observe_jobs`] finds what it did by
//! comparing the job pool with its last look. The original fixture's worker is synchronous, so
//! that function also waits for each worker it finds started. Pause
//! control runs through the production session state loop in a modal editor frame, which
//! derives its predicates from the session pause; the tick enters `tick` directly, which makes
//! the network client decision, and the editor frame's other phases are outside this test.
//! The scheduler's pause post runs the production command
//! chain (the post of `CmdPause` and the session's `CmdPause`) over test-side
//! command, cost, finance and session leaves; its trace entry is recorded where the executed
//! command reports the pause change, as the session pause state it leaves.
use super::*;
use crate::framerate_type::testing::{self as framerate, Effect};
use crate::linkgraph::{
    job::clean_pool,
    live::{LINKGRAPH_POOL, LinkGraph, fixture::TestLinkGraphs},
};
use crate::linkgraph_type::{DistributionType, LinkGraphID, LinkGraphJobID};
use crate::openttd::PauseModes;
use crate::pool::PoolCore;
use crate::services::CommandServices;
use crate::settings_type::LinkGraphSettings;
use crate::test_kit::{TestStations, leak};
use crate::timer_game_common::{set_economy_date, set_economy_date_fract};
use std::collections::BTreeMap;
use std::ptr::null_mut;
use std::sync::atomic::Ordering;

/// What [`observe_jobs`] last saw of a pooled job.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SeenJob {
    index: LinkGraphJobID,
    graph: LinkGraphID,
    started: bool,
}

/// The fixture's globals.
struct Fixture {
    trace: Vec<[i32; 3]>,
    graphs: Option<TestLinkGraphs>,
    tags: BTreeMap<LinkGraphID, u16>,
    /// The job pool as [`observe_jobs`] last saw it.
    jobs: Vec<SeenJob>,
    services: *const Services,
    /// The session's and the command chain's tables, and `_networking`.
    post: Option<crate::game_state::ServiceGuard<crate::command_post::Services>>,
    command: *const CommandServices,
    session: *const crate::session::Services,
    world: *const crate::genworld::WorldServices,
}
/// Process-wide, as the probe's globals are.
static FIXTURE: GameState<Fixture> = GameState::new(Fixture {
    trace: Vec::new(),
    graphs: None,
    tags: BTreeMap::new(),
    jobs: Vec::new(),
    services: std::ptr::null(),
    post: None,
    command: std::ptr::null(),
    session: std::ptr::null(),
    world: std::ptr::null(),
});
/// No production entry is called while the fixture is borrowed.
#[expect(
    unsafe_code,
    reason = "borrows the process-wide fixture state in a single-threaded test"
)]
fn with<R>(f: impl FnOnce(&mut Fixture) -> R) -> R {
    // SAFETY: The process runs one test; the borrow ends with `f`.
    f(unsafe { &mut *FIXTURE.get() })
}
fn graph_tag(id: LinkGraphID) -> u16 {
    with(|f| *f.tags.get(&id).expect("fixture graph tag"))
}

fn observe(entry: [i32; 3]) {
    with(|f| f.trace.push(entry));
}
/// Record what happened to the pooled jobs since the last call: each deletion (3), then each
/// new job (2) and each start (4), whose worker has completed when this returns.
#[expect(unsafe_code, reason = "reads members of the live jobs")]
fn observe_jobs() {
    let mut now = Vec::new();
    for job in JOB_POOL.iter() {
        // SAFETY: A live job; the worker touches neither member.
        let (index, started) = unsafe { ((*job).index, (*job).thread.is_some()) };
        now.push(SeenJob {
            index,
            graph: Job::link_graph_index(job),
            started,
        });
    }
    let before = with(|f| std::mem::replace(&mut f.jobs, now.clone()));
    let last = |job: &SeenJob| before.iter().find(|seen| seen.index == job.index);
    for gone in &before {
        if !now.iter().any(|job| job.index == gone.index) {
            observe([3, gone.index.base().into(), gone.graph.base().into()]);
        }
    }
    for job in &now {
        if last(job).is_none() {
            observe([2, job.index.base().into(), graph_tag(job.graph).into()]);
        }
        if job.started && last(job).is_none_or(|seen| !seen.started) {
            observe([4, job.index.base().into(), 0]);
            let pooled = JOB_POOL.get(job.index);
            // SAFETY: A live job; the worker does not touch its handle.
            while unsafe { &(*pooled).thread }
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(
                Job::is_job_completed(pooled),
                "the worker ran every handler"
            );
        }
    }
}

/// `LinkGraph(id, count, label)`: a canonical record of `count` nodes dated 90, last
/// compressed on 100, allocated in `LINKGRAPH_POOL`.
fn new_graph(index: LinkGraphID, count: u16, tag: u16) -> *mut Graph {
    with(|f| {
        let graph = f.graphs.as_mut().expect("fixture graphs").add(
            index,
            crate::cargo_type::CargoType::from_base(0),
            |g| {
                g.last_compression = EconomyDate::from_base(100);
                g.init(count.into());
                for node in &mut *g.nodes {
                    node.last_update = EconomyDate::from_base(90);
                }
            },
        );
        f.tags.insert(index, tag);
        graph
    })
}
/// `LinkGraphJob(graph)`, never due and not started.
#[expect(unsafe_code, reason = "reads a live fixture graph")]
fn new_job(graph: *const Graph) -> *mut Job {
    assert!(JOB_POOL.can_allocate(1));
    let job = JOB_POOL.allocate(|index| {
        // SAFETY: The live graph in `LINKGRAPH_POOL`.
        Job::new(index, unsafe { &*graph }, settings_game().linkgraph.get())
    });
    set_due(job, false);
    observe_jobs();
    job
}
/// `Recycle`: free the prior graph at slot 1, emplace a two-node replacement in slot 1, and
/// queue it twice.
#[expect(unsafe_code, reason = "deletes the prior fixture graph at slot 1")]
fn recycle() {
    let slot1 = LinkGraphID::from_base(1);
    if let Some(previous) = LINKGRAPH_POOL.get_if_valid(slot1) {
        // SAFETY: `previous` is live in `LINKGRAPH_POOL` and no longer queued.
        unsafe { live::delete_graph(previous) };
    }
    let replacement = new_graph(slot1, 2, 19);
    queue(replacement);
    queue(replacement);
}
#[expect(unsafe_code, reason = "stores one atomic member of a live job")]
fn set_due(job: *mut Job, due: bool) {
    // SAFETY: A live job.
    unsafe { &(*job).join_date }.store(if due { 0 } else { i32::MAX }, Ordering::Relaxed);
}
#[expect(unsafe_code, reason = "stores one atomic member of a live job")]
fn set_completed(job: *mut Job, completed: bool) {
    // SAFETY: A live job.
    unsafe { &(*job).completed }.store(completed, Ordering::Release);
}

/// `PerformanceMeasurer::SetInactive` (0) or the construction (1) and destruction (2) of the
/// client's `PerformanceMeasurer` around the join, after what the jobs did before it.
fn linkgraph_framerate(effect: Effect) {
    observe_jobs();
    match effect {
        Effect::MeasurerSetInactive(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 0, 0]),
        Effect::MeasurerBegin(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 1, 0]),
        Effect::MeasurerEnd(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 2, 0]),
        _ => {}
    }
}
fn new_thread(name: &'static str) {
    assert_eq!(name, "ottd:linkgraph");
}

extern "C" fn world() -> *const crate::genworld::WorldServices {
    with(|f| f.world)
}
extern "C" fn frame_begin(
    storage: *mut crate::session::FrameStorage,
) -> *mut crate::session::Frame {
    storage.cast()
}
extern "C" fn frame_end(_: *mut crate::session::Frame, _: *mut crate::session::Frame) -> bool {
    true
}
extern "C" fn no() -> bool {
    false
}
/// The company table that a pause change asks for the network.
extern "C" fn company() -> *const crate::company::Services {
    session().company
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn command() -> &'static CommandServices {
    // SAFETY: As above.
    unsafe { &*with(|f| f.command) }
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn session() -> &'static crate::session::Services {
    // SAFETY: As above.
    unsafe { &*with(|f| f.session) }
}
/// The executed `CmdPause` redraws the status bar: the trace records whether the session is now
/// paused for the link graph.
fn status_bar(effect: &crate::window_func::testing::Effect) {
    if !matches!(
        effect,
        crate::window_func::testing::Effect::SetWindowDirty(
            crate::window_type::WindowClass::WC_STATUS_BAR,
            _
        )
    ) {
        return;
    }
    let paused = crate::session::pause_mode().test(PauseMode::LinkGraph);
    observe([7, paused.into(), 0]);
}

#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn services() -> &'static Services {
    // SAFETY: Installed by the test for its whole run.
    unsafe { &*with(|f| f.services) }
}
fn import(schedule: &[*mut Graph], running: &[*mut Job]) {
    // As the LGRS chunk loads them in place.
    access(|q| {
        q.schedule = schedule.to_vec().into();
        q.running = running.to_vec().into();
    });
}
/// The fixture's `Capture`: both queue lengths, then each queued graph's tag and each
/// running job with its graph.
#[expect(unsafe_code, reason = "reads queued fixture graphs and running jobs")]
fn capture() {
    let (schedule, running): (Vec<_>, Vec<_>) = access(|q| {
        (
            q.schedule.iter().copied().collect(),
            q.running.iter().copied().collect(),
        )
    });
    let length = |len: usize| i32::try_from(len).expect("fixture queue length");
    observe([20, length(schedule.len()), length(running.len())]);
    for graph in schedule {
        // SAFETY: Queued records of live fixture graphs.
        let id = unsafe { (*graph).index };
        observe([21, graph_tag(id).into(), 0]);
    }
    for job in running {
        // SAFETY: Running jobs are live.
        let index = unsafe { (*job).index };
        observe([
            22,
            index.base().into(),
            Job::link_graph_index(job).base().into(),
        ]);
    }
}
fn queue(graph: *mut Graph) {
    super::queue(graph);
}
/// `OnTick_LinkGraph` at `date` and `fract`; `client` sets `_networking` without a server.
fn tick(date: i32, fract: u16, client: bool) {
    set_economy_date(EconomyDate::from_base(date));
    set_economy_date_fract(fract);
    crate::network::set_networking(client);
    on_tick_link_graph(services());
    observe_jobs();
    crate::network::set_networking(false);
}
/// The session's state loop on day 1, fraction 19, in a modal editor frame under the pause
/// `modes`: the frame runs the scheduler's pause control and returns for the modal window.
fn pause_frame(modes: PauseModes) {
    set_economy_date(EconomyDate::from_base(1));
    set_economy_date_fract(19);
    crate::session::set_pause_mode(modes);
    framerate::take();
    let completed = crate::session::state_game_loop(session(), null_mut());
    assert!(completed, "the modal frame completes");
    // `StateGameLoop`'s paused measurements (`openttd.cpp:1218-1224`).
    assert_eq!(
        framerate::take(),
        [
            PerformanceElement::PFE_GAMELOOP,
            PerformanceElement::PFE_GL_ECONOMY,
            PerformanceElement::PFE_GL_TRAINS,
            PerformanceElement::PFE_GL_ROADVEHS,
            PerformanceElement::PFE_GL_SHIPS,
            PerformanceElement::PFE_GL_AIRCRAFT,
            PerformanceElement::PFE_GL_LANDSCAPE,
        ]
        .map(Effect::MeasurerPaused),
        "the paused frame's measurements"
    );
}
/// The after-load pause control on day 1, fraction 19, on an unpaused game.
fn after_load_pause() {
    set_economy_date(EconomyDate::from_base(1));
    set_economy_date_fract(19);
    crate::session::set_pause_mode(PauseModes::default());
    after_load_link_graph_pause_control();
    if crate::session::pause_mode().test(PauseMode::LinkGraph) {
        observe([8, 1, 0]);
    }
}

/// `_settings_game.linkgraph`: a two-day `recalc_interval`, the least `accuracy`, and the longest
/// `recalc_time`, so that a job is due only where the test says so.
const SETTINGS: LinkGraphSettings = LinkGraphSettings {
    recalc_time: u16::MAX,
    recalc_interval: 4,
    distribution_pax: DistributionType::DT_MANUAL,
    distribution_mail: DistributionType::DT_MANUAL,
    distribution_armoured: DistributionType::DT_MANUAL,
    distribution_default: DistributionType::DT_MANUAL,
    accuracy: 2,
    demand_size: 0,
    demand_distance: 0,
    short_path_saturation: 0,
};

/// Install the fixture's pools and services.
fn install() -> InstallGuard {
    install_with(crate::test_tables::SHARED.not_reached)
}
/// [`install`], with `not_reached` as the shared table's `NOT_REACHED()`.
fn install_with(not_reached: crate::services_assert::NotReached) -> InstallGuard {
    crate::thread::testing::observe_new_threads(new_thread);
    // The workers read the map's dimensions.
    crate::map_func::fixture::without_tiles(6, 1 << 12, true);
    settings_game().linkgraph.set(SETTINGS);
    // The strictest level, which still admits a server setting command such as `CMD_PAUSE`.
    settings_game()
        .construction
        .command_pause_level
        .set(crate::command_type::CommandPauseLevel::NoActions);
    let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
        map: crate::map_func::fixture::statics(),
        not_reached,
        station_pool: leak(TestStations::new()).slot(),
        ..crate::test_tables::SHARED
    }));
    let graph_pool = TestLinkGraphs::with_assertions();
    with(|f| {
        f.trace.clear();
        f.graphs = Some(graph_pool);
        f.tags.clear();
        f.jobs.clear();
    });
    let schedule: &'static Services = leak(Services {
        links: leak(crate::station_service::Links {
            ..crate::test_tables::STATION_LINKS
        }),
        shared,
        stations: leak(crate::station_service::World {
            shared,
            ..crate::test_tables::STATION_WORLD
        }),
    });
    with(|f| f.services = schedule);
    let guard = InstallGuard { schedule };
    install_session(shared, schedule);
    guard
}
/// The session's and the command chain's leaves: a current company without finances, the
/// fixture's network flag with no server, a modal window, no scripts, no shift press and no
/// desync log, a success cost, and a pause change that is observed.
fn install_session(shared: &'static crate::services::Services, schedule: &'static Services) {
    let commands: &'static CommandServices = Box::leak(Box::new(CommandServices {
        company,
        shared,
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        ..crate::test_tables::COMMANDS
    }));
    let post =
        crate::command_post::bind_for_test(Box::leak(Box::new(crate::command_post::Services {
            command,
            session,
            ..crate::test_tables::COMMAND_POST
        })));
    let company: &'static _ = Box::leak(Box::new(crate::company::Services {
        ..crate::test_tables::COMPANY
    }));
    crate::window_func::testing::observe(Some(status_bar));
    crate::progress::set_modal_progress(true);
    let sessions: &'static _ = Box::leak(Box::new(crate::session::Services {
        company,
        shared,
        schedule,
        world,
        state_frame_begin: frame_begin,
        state_frame_end: frame_end,
        scripts_enabled: no,
        ..crate::test_tables::SESSION
    }));
    with(|f| {
        f.post = Some(post);
        f.command = commands;
        f.session = sessions;
        f.world = &crate::test_tables::WORLD;
    });
}
/// After the fixture's `ShiftDates` and `Clear`: each pooled graph's compression and first
/// node dates, then each pooled job's join date and abort flag.
#[expect(unsafe_code, reason = "reads live pooled graphs and jobs")]
fn observe_dates() {
    for graph in LINKGRAPH_POOL.iter() {
        // SAFETY: Live fixture graph; copied before recording.
        let (tag, compressed, updated) = unsafe {
            (
                graph_tag((*graph).index),
                (*graph).last_compression.base(),
                (*graph).nodes.as_slice()[0].last_update.base(),
            )
        };
        observe([30, tag.into(), compressed]);
        observe([31, tag.into(), updated]);
    }
    for job in JOB_POOL.iter() {
        // SAFETY: Live jobs whose workers have completed; copied before recording.
        let (index, join_date, aborted) = unsafe {
            (
                (*job).index,
                Job::join_date(job).base(),
                Job::is_job_aborted(job),
            )
        };
        observe([32, index.base().into(), join_date]);
        observe([33, index.base().into(), aborted.into()]);
    }
}
/// The fixture's `Run`, step for step; returns its trace.
fn run(schedule: &'static Services) -> Vec<[i32; 3]> {
    import(&[], &[]);
    pause_frame(PauseModes::default());
    pause_frame(PauseModes::from_element(PauseMode::LinkGraph));
    after_load_pause();
    let small = new_graph(LinkGraphID::from_base(0), 1, 10);
    let large = new_graph(LinkGraphID::from_base(1), 2, 11);
    let unqueued = new_graph(LinkGraphID::from_base(2), 3, 12);
    tick(0, 21, false);
    import(&[small], &[]);
    tick(0, 21, false);
    capture();
    import(&[], &[]);
    // A duplicate first pointer ends the rotation early.
    queue(small);
    queue(small);
    queue(large);
    tick(0, 20, false);
    tick(0, 21, false);
    capture();
    dequeue(small);
    // The synchronous spawn completes before the job joins the running queue.
    tick(0, 21, false);
    capture();
    let first = JOB_POOL.get(LinkGraphJobID::from_base(0));
    let second = new_job(large);
    set_due(second, true);
    // No worker starts for this job, whose join publishes the flows of its two nodes.
    super::run(schedule.shared, second);
    import(&[small], &[first, second]);
    // Only the front job, which is not due, is observed; its completion is not read.
    pause_frame(PauseModes::default());
    pause_frame(PauseModes::from_element(PauseMode::LinkGraph));
    after_load_pause();
    tick(1, 21, false);
    capture();
    set_due(first, true);
    set_completed(first, false);
    pause_frame(PauseModes::default());
    pause_frame(PauseModes::from_element(PauseMode::LinkGraph));
    after_load_pause();
    pause_frame(PauseModes::from_element(PauseMode::Normal));
    set_completed(first, true);
    pause_frame(PauseModes::from_element(PauseMode::LinkGraph));
    pause_frame(PauseModes::default());
    tick(1, 21, true);
    capture();
    // Graph ID 1 is recycled and queued twice when the join looks it up. The original's fixture
    // does this in the job's destruction, after which `JoinNext` reads the same state.
    import(&[small], &[second]);
    recycle();
    tick(1, 21, false);
    capture();
    let listed = new_job(small);
    let unlisted = new_job(unqueued);
    import(&[small], &[listed]);
    spawn_all(schedule);
    observe_jobs();
    shift_dates(EconomyDate::from_base(-17));
    clear();
    observe_dates();
    capture();
    // Clear must not delete the jobs.
    assert!(JOB_POOL.iter().eq([listed, unlisted]));
    with(|f| std::mem::take(&mut f.trace))
}

/// Joins and frees the jobs, clears queues, then unpublishes the fixture's global tables before
/// dropping the graph pool, so `FIXTURE` retains no dangling table or pool pointer once the test
/// ends by return or panic. Returned by [`install`] and [`install_with`].
#[must_use]
struct InstallGuard {
    schedule: &'static Services,
}
impl Drop for InstallGuard {
    fn drop(&mut self) {
        clean_pool();
        import(&[], &[]);
        let _graphs = with(|f| {
            // Unpublish all five tables before dropping the graph pool.
            f.services = std::ptr::null();
            f.post = None;
            f.command = std::ptr::null();
            f.session = std::ptr::null();
            f.world = std::ptr::null();
            f.jobs.clear();
            f.tags.clear();
            f.graphs.take()
        });
    }
}

/// A test that panics after `install` leaves no table or pool published.
#[test]
fn a_panic_after_install_unpublishes_the_tables() {
    const AFTER_INSTALL: &str = "a failed check after install";
    let published = std::cell::Cell::new(false);
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = install();
        published.set(with(|f| {
            !f.services.is_null()
                && f.post.is_some()
                && !f.command.is_null()
                && !f.session.is_null()
                && !f.world.is_null()
                && f.graphs.is_some()
        }));
        std::panic::panic_any(AFTER_INSTALL);
    }));
    assert!(published.get(), "install published all five tables");
    let payload = unwound.expect_err("the test body unwinds");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&AFTER_INSTALL));
    assert!(with(|f| {
        f.services.is_null()
            && f.post.is_none()
            && f.command.is_null()
            && f.session.is_null()
            && f.world.is_null()
            && f.graphs.is_none()
    }));
}

#[test]
fn schedule_trace_matches_original() {
    // `CmdPause`'s window calls go to the recorder.
    crate::window_func::testing::take();
    let saved = (
        crate::timer_game_common::economy_date(),
        crate::timer_game_common::economy_date_fract(),
        crate::session::pause_mode(),
    );
    let guard = install();
    let schedule = guard.schedule;
    framerate::take();
    framerate::observe(Some(linkgraph_framerate));
    let trace = run(schedule);
    framerate::observe(None);
    clean_pool();
    import(&[], &[]);
    drop(guard);
    with(|f| f.trace.clear());
    set_economy_date(saved.0);
    set_economy_date_fract(saved.1);
    crate::session::set_pause_mode(saved.2);
    crate::window_func::testing::take();

    let oracle = crate::oracle::parse(include_str!("schedule-oracle.txt"));
    let compared = crate::oracle::check(
        &oracle,
        "trace",
        trace
            .iter()
            .enumerate()
            .map(|(index, [kind, a, b])| (format!("entry {index}"), format!("{kind} {a} {b}"))),
    );
    assert_eq!(compared, 47);
}

/// What the ending children write before they exit with `ENDED`.
const ENDED_MARKER: &str = "openttd-rust test: scheduler fatal path reached";
const ENDED: i32 = 86;

/// Both queue lengths.
fn queue_lengths() -> (usize, usize) {
    access(|q| (q.schedule.len(), q.running.len()))
}
/// End the child where the fatal path is reached, when the queues hold `expected`.
fn end_with_queues(expected: (usize, usize)) -> ! {
    let lengths = queue_lengths();
    if lengths == expected {
        eprintln!("{ENDED_MARKER}");
        std::process::exit(ENDED);
    }
    eprintln!("queue lengths at the fatal path: {lengths:?}");
    std::process::exit(1);
}

/// `Queue` asserts `LinkGraph::Get(lg->index) == lg` before it queues: a graph its pool slot
/// does not hold ends on the native assertion with the schedule still empty.
#[test]
#[expect(unsafe_code, reason = "frees slot 1 before queueing a detached graph")]
fn queue_asserts_the_graph_is_its_pool_slot() {
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        end_with_queues((0, 0));
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    crate::services_assert::bind_test_check(check);
    let _guard = install();
    import(&[], &[]);
    // Allocate and free slot 1 so `first_unused > 1` with slot 1 empty, then pass a live detached
    // graph claiming index 1 (zero UAF when `queue` reads `(*lg).index`).
    let slot1 = new_graph(LinkGraphID::from_base(1), 2, 10);
    // SAFETY: `slot1` is live in `LINKGRAPH_POOL`, not read after deletion.
    unsafe { live::delete_graph(slot1) };
    let mut detached = Box::new(LinkGraph {
        index: LinkGraphID::from_base(1),
        ..LinkGraph::new(crate::cargo_type::CargoType::from_base(0))
    });
    detached.init(2);
    queue(&raw mut *detached);
    unreachable!("the assertion ends the child");
}

/// `Pool::Get` asserts `index < first_unused` before it reads the slot: a lookup at the live
/// extent, whose initialized slot holds a graph, ends on that assertion, before any read.
#[test]
#[expect(
    unsafe_code,
    reason = "sets LINKGRAPH_POOL's live extent and calls `LINKGRAPH_POOL.get` over it in place"
)]
fn pool_get_asserts_the_extent() {
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        eprintln!("{ENDED_MARKER}");
        std::process::exit(ENDED);
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    crate::services_assert::bind_test_check(check);
    let _guard = install();
    new_graph(LinkGraphID::from_base(1), 2, 10);
    // SAFETY: `LINKGRAPH_POOL` is never freed; slot 1 stays initialized and holds the graph.
    unsafe { (*PoolCore::descriptor(LINKGRAPH_POOL.core())).first_unused = 1 };
    let record = LINKGRAPH_POOL.get(LinkGraphID::from_base(1));
    unreachable!("the extent assertion ends the child before the lookup returns {record:?}");
}

/// `SpawnNext` asserts `LinkGraph::Get(next->index) == next` before it pops the graph: a graph
/// whose slot is empty ends on the native assertion, still queued.
#[test]
#[expect(unsafe_code, reason = "frees slot 0 before ticking a detached graph")]
fn spawn_next_asserts_the_graph_is_its_pool_slot() {
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        end_with_queues((1, 0));
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    crate::services_assert::bind_test_check(check);
    let _guard = install();
    // Allocate and free slot 0 so `first_unused > 0` with slot 0 empty, then import a live
    // detached graph claiming index 0 (zero UAF when `spawn_next` reads `(*next).index`).
    let slot0 = new_graph(LinkGraphID::from_base(0), 2, 10);
    // SAFETY: `slot0` is live in `LINKGRAPH_POOL`, not read after deletion.
    unsafe { live::delete_graph(slot0) };
    let mut detached = Box::new(LinkGraph {
        index: LinkGraphID::from_base(0),
        ..LinkGraph::new(crate::cargo_type::CargoType::from_base(0))
    });
    detached.init(2);
    import(&[&raw mut *detached], &[]);
    tick(0, 21, false);
    unreachable!("the assertion ends the child");
}

/// `SpawnNext` reaches `NOT_REACHED()` when `LinkGraphJob::CanAllocateItem()` is false: the
/// graph has left the schedule, and no job was made.
#[test]
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn spawn_next_without_a_free_job_is_not_reached() {
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        if JOB_POOL.iter().next().is_some() {
            eprintln!("a job was made before NOT_REACHED");
            std::process::exit(1);
        }
        end_with_queues((0, 0));
    }
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("no assertion fails before NOT_REACHED");
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    let guard = install_with(not_reached);
    let schedule = guard.schedule;
    // SAFETY: The leaked shared table and this thread's map statics live through the child.
    unsafe { crate::services_assert::bind_test_policy(check, schedule.shared) };
    import(&[], &[]);
    let graph = new_graph(LinkGraphID::from_base(0), 2, 10);
    queue(graph);
    // Every job slot is in use.
    // SAFETY: The live job pool's descriptor.
    unsafe {
        let jobs = PoolCore::descriptor(JOB_POOL.core());
        (*jobs).items = (*jobs).max_size;
    }
    tick(0, 21, false);
    unreachable!("NOT_REACHED ends the child");
}

/// A corrupt save can list one job twice. `SpawnThread` stores the second `std::thread` over the
/// first, which nothing has joined, and `std::thread::operator=` ends the program.
#[test]
fn spawning_a_job_that_has_a_thread_terminates() {
    crate::services_assert::isolate_test!(
        isolate_test_aborts,
        "terminate called without an active exception\n",
    );
    let guard = install();
    let job = new_job(new_graph(LinkGraphID::from_base(0), 2, 10));
    import(&[], &[job, job]);
    spawn_all(guard.schedule);
    unreachable!("the second thread of the job ends the child");
}
