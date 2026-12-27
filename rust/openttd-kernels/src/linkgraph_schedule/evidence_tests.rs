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
    live::{LinkGraph, NativeGraph},
};
use crate::linkgraph_type::{DistributionType, LinkGraphID, LinkGraphJobID};
use crate::openttd::PauseModes;
use crate::pool::{PoolCore, PoolDescriptor, PoolSlot};
use crate::services::CommandServices;
use crate::settings_type::LinkGraphSettings;
use crate::test_kit::{TestPool, TestStations, leak};
use crate::timer_game_common::{set_economy_date, set_economy_date_fract};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::Ordering;

/// The fixture's `LinkGraph` shell: its pool index and the tag its trace entries name.
struct GraphShell {
    index: LinkGraphID,
    tag: u16,
    owner: *mut Graph,
}
/// What [`observe_jobs`] last saw of a pooled job.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SeenJob {
    index: LinkGraphJobID,
    graph: LinkGraphID,
    started: bool,
}

/// Slots of the graph pool.
const SLOTS: usize = 4;

/// The fixture's globals.
struct Fixture {
    trace: Vec<[i32; 3]>,
    graphs: Option<TestPool<LinkGraphID, LinkGraph, c_void>>,
    /// The job pool as [`observe_jobs`] last saw it.
    jobs: Vec<SeenJob>,
    /// The fixture's static `replacement` graph, emplaced by each recycle.
    replacement: *mut GraphShell,
    services: *const Services,
    /// The session's and the command chain's tables, and `_networking`.
    post: Option<crate::game_state::ServiceGuard<crate::command_post::Services>>,
    command: *const CommandServices,
    session: *const crate::session::Services,
    world: *const crate::genworld::WorldServices,
    networking: bool,
}
/// Process-wide, as the probe's globals are.
static FIXTURE: GameState<Fixture> = GameState::new(Fixture {
    trace: Vec::new(),
    graphs: None,
    jobs: Vec::new(),
    replacement: null_mut(),
    services: std::ptr::null(),
    post: None,
    command: std::ptr::null(),
    session: std::ptr::null(),
    world: std::ptr::null(),
    networking: false,
});
/// No production entry is called while the fixture is borrowed.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn with<R>(f: impl FnOnce(&mut Fixture) -> R) -> R {
    // SAFETY: The process runs one test; the borrow ends with `f`.
    f(unsafe { &mut *FIXTURE.get() })
}
fn graphs() -> *mut PoolDescriptor {
    with(|f| {
        f.graphs
            .as_ref()
            .map_or(null_mut(), TestPool::descriptor_mut)
    })
}

fn observe(entry: [i32; 3]) {
    with(|f| f.trace.push(entry));
}
/// Record what happened to the pooled jobs since the last call: each deletion (3), then each
/// new job (2) and each start (4), whose worker has completed when this returns.
#[expect(
    unsafe_code,
    reason = "reads members of the live jobs and graph shells"
)]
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
            let shell = slot(graphs(), job.graph.base()).shell.cast::<GraphShell>();
            // SAFETY: The live fixture graph the new job copied.
            observe([2, job.index.base().into(), unsafe { (*shell).tag }.into()]);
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
// SAFETY (the slot helpers): `pool` is a live fixture pool and `index` below `SLOTS`; each
// copies one slot in or out, so no borrow outlives the call.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn slot(pool: *mut PoolDescriptor, index: u16) -> PoolSlot {
    unsafe {
        if usize::from(index) < (*pool).slots.len() {
            *(*pool).slots.as_mut_ptr().add(usize::from(index))
        } else {
            PoolSlot {
                shell: null_mut(),
                record: null_mut(),
            }
        }
    }
}
fn graph_shells() -> Vec<*mut GraphShell> {
    (0..u16::try_from(SLOTS).expect("fixture slot count"))
        .map(|index| slot(graphs(), index).shell.cast::<GraphShell>())
        .filter(|shell| !shell.is_null())
        .collect()
}

/// `LinkGraph(id, count, label)`: a canonical record of `count` nodes dated 90, last
/// compressed on 100, published in the graph pool.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn new_graph(index: LinkGraphID, count: u16, tag: u16) -> *mut GraphShell {
    let owner = Box::into_raw(Box::new(LinkGraph::new(
        crate::cargo_type::CargoType::from_base(0),
    )));
    let shell = Box::into_raw(Box::new(GraphShell { index, tag, owner }));
    // SAFETY: `owner` is the fresh, uniquely owned record.
    unsafe {
        (*owner).shell = shell.cast::<NativeGraph>();
        (*owner).index = index;
        (*owner).last_compression = EconomyDate::from_base(100);
        (*owner).init(count.into());
        for node in &mut *(*owner).nodes {
            node.last_update = EconomyDate::from_base(90);
        }
    }
    with(|f| {
        f.graphs.as_mut().expect("fixture graphs").insert(
            usize::from(index.base()),
            shell.cast(),
            owner,
        );
    });
    shell
}
/// `~LinkGraph`: a shell recycled out of its slot leaves the slot to its replacement.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn delete_graph(shell: *mut GraphShell) {
    // SAFETY: `shell` came from `new_graph` and is deleted once.
    let shell = unsafe { Box::from_raw(shell) };
    if slot(graphs(), shell.index.base()).shell == (&raw const *shell).cast_mut().cast() {
        with(|f| {
            f.graphs
                .as_mut()
                .expect("fixture graphs")
                .remove(usize::from(shell.index.base()));
        });
    }
    // SAFETY: The shell's own record, no longer queued.
    drop(unsafe { Box::from_raw(shell.owner) });
}
/// `LinkGraphJob(graph)`, never due and not started.
#[expect(unsafe_code, reason = "reads a live fixture graph and its record")]
fn new_job(graph: *const GraphShell) -> *mut Job {
    assert!(JOB_POOL.can_allocate(1));
    let s = services();
    let job = JOB_POOL.allocate(s.shared, |index| {
        // SAFETY: The live graph's record.
        Job::new(
            index,
            unsafe { &*(*graph).owner },
            settings_game().linkgraph.get(),
        )
    });
    set_due(job, false);
    observe_jobs();
    job
}
/// `Recycle`: emplace a two-node replacement in graph slot 1 and queue it twice.
fn recycle() {
    let previous = with(|f| std::mem::replace(&mut f.replacement, null_mut()));
    if !previous.is_null() {
        delete_graph(previous);
    }
    let replacement = new_graph(LinkGraphID::from_base(1), 2, 19);
    with(|f| f.replacement = replacement);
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

extern "C" fn networking() -> bool {
    with(|f| f.networking)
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
/// `_settings_game.construction.command_pause_level`: the strictest level, which still
/// admits a server setting command such as `CMD_PAUSE`.
/// `CMD_PAUSE`'s traits (`misc_cmd.h`): `{Server, NoEst}`, `ServerSetting`.
extern "C" fn pause_flags(cmd: u8) -> u16 {
    use crate::command_type::{CommandFlag, CommandFlags};
    assert_eq!(
        cmd,
        crate::command_type::Commands::CMD_PAUSE.to_underlying()
    );
    CommandFlags::from_element(CommandFlag::Server)
        .with(CommandFlags::from_element(CommandFlag::NoEst))
        .base()
}
extern "C" fn pause_type(cmd: u8) -> u8 {
    assert_eq!(
        cmd,
        crate::command_type::Commands::CMD_PAUSE.to_underlying()
    );
    crate::command_type::CommandType::ServerSetting.to_underlying()
}
extern "C" fn command_valid(cmd: u8) -> bool {
    cmd < crate::command_type::Commands::CMD_END.to_underlying()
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn import(schedule: &[*mut GraphShell], running: &[*mut Job]) {
    // SAFETY: Live fixture shells.
    let graphs: Vec<*mut Graph> = schedule.iter().map(|&g| unsafe { (*g).owner }).collect();
    // As the LGRS chunk loads them in place.
    access(|q| {
        q.schedule = graphs.into();
        q.running = running.to_vec().into();
    });
}
/// The fixture's `Capture`: both queue lengths, then each queued graph's tag and each
/// running job with its graph.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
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
        observe([
            21,
            unsafe { (*(*graph).shell.cast::<GraphShell>()).tag }.into(),
            0,
        ]);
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn queue(graph: *mut GraphShell) {
    // SAFETY: A live fixture graph.
    super::queue(services(), unsafe { (*graph).owner });
}
/// `OnTick_LinkGraph` at `date` and `fract`; `client` sets `_networking` without a server.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn tick(date: i32, fract: u16, client: bool) {
    set_economy_date(EconomyDate::from_base(date));
    set_economy_date_fract(fract);
    with(|f| f.networking = client);
    // SAFETY: Installed by the test for its whole run.
    let company = unsafe { &*session().company };
    on_tick_link_graph(services(), company);
    observe_jobs();
    with(|f| f.networking = false);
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
    let graph_pool = TestPool::<LinkGraphID, LinkGraph, c_void>::new(SLOTS);
    let graphs: &'static _ = Box::leak(Box::new(crate::linkgraph::live::Services {
        pool: graph_pool.descriptor_slot(),
        ..crate::test_tables::LINK_GRAPHS
    }));
    with(|f| {
        f.trace.clear();
        f.graphs = Some(graph_pool);
        f.jobs.clear();
    });
    let schedule: &'static Services = leak(Services {
        graphs,
        links: leak(crate::station_service::Links {
            graphs,
            ..crate::test_tables::STATION_LINKS
        }),
        shared,
        stations: leak(crate::station_service::World {
            graphs,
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
    let finance: &'static _ = Box::leak(Box::new(crate::company::FinanceServices {
        networking,
        pool: crate::test_kit::no_company_pool(),
        ..crate::test_tables::FINANCE
    }));
    let commands: &'static CommandServices = Box::leak(Box::new(CommandServices {
        command_flags: pause_flags,
        command_type: pause_type,
        command_valid,
        company,
        finance,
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
        finance,
        network_server: no,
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn observe_dates() {
    for graph in graph_shells() {
        // SAFETY: Live fixture graphs and their records; copied before recording.
        let (tag, compressed, updated) = unsafe {
            let owner = (*graph).owner;
            (
                (*graph).tag,
                (*owner).last_compression.base(),
                (*owner).nodes.as_slice()[0].last_update.base(),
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
/// The fixture's `Run`, step for step; returns its trace and the shells to delete.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn run(schedule: &'static Services) -> (Vec<[i32; 3]>, [*mut GraphShell; 3]) {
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
    // SAFETY: A live fixture graph.
    dequeue(unsafe { (*small).owner });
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
    shift_dates(schedule, EconomyDate::from_base(-17));
    clear();
    observe_dates();
    capture();
    // Clear must not delete the jobs.
    assert!(JOB_POOL.iter().eq([listed, unlisted]));
    (
        with(|f| std::mem::take(&mut f.trace)),
        [small, large, unqueued],
    )
}

/// Joins and frees the jobs, then unpublishes the fixture's five global tables before dropping
/// the graph pool, so
/// `FIXTURE` retains no dangling table or pool pointer once the test ends by return or panic.
/// Returned by [`install`] and [`install_with`].
#[must_use]
struct InstallGuard {
    schedule: &'static Services,
}
impl Drop for InstallGuard {
    fn drop(&mut self) {
        clean_pool();
        let _graphs = with(|f| {
            // Unpublish all five tables before dropping the graph pool.
            f.services = std::ptr::null();
            f.post = None;
            f.command = std::ptr::null();
            f.session = std::ptr::null();
            f.world = std::ptr::null();
            f.jobs.clear();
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
    let (trace, graphs) = run(schedule);
    framerate::observe(None);
    clean_pool();
    import(&[], &[]);
    let replacement = with(|f| std::mem::replace(&mut f.replacement, null_mut()));
    for graph in [graphs[0], graphs[1], graphs[2], replacement] {
        delete_graph(graph);
    }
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
fn queue_asserts_the_graph_is_its_pool_slot() {
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        end_with_queues((0, 0));
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    crate::services_assert::bind_test_check(check);
    let _guard = install();
    import(&[], &[]);
    let graph = new_graph(LinkGraphID::from_base(1), 2, 10);
    with(|f| f.graphs.as_mut().expect("fixture graphs").remove(1));
    queue(graph);
    unreachable!("the assertion ends the child");
}

/// `Pool::Get` asserts `index < first_unused` before it reads the slot: a lookup at the live
/// extent, whose initialized slot holds a graph, ends on that assertion, before any read.
#[test]
#[allow(
    unsafe_code,
    reason = "sets a fixture pool's live extent and calls `Pool::Get` over it in place"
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
    // SAFETY: The live fixture pool; slot 1 stays initialized and holds the graph.
    unsafe { (*graphs()).first_unused = 1 };
    // SAFETY: As above.
    let record = unsafe { services().graphs().pool().get(LinkGraphID::from_base(1)) };
    unreachable!("the extent assertion ends the child before the lookup returns {record:?}");
}

/// `SpawnNext` asserts `LinkGraph::Get(next->index) == next` before it pops the graph: a graph
/// whose slot was emptied after it was queued ends on the native assertion, still queued.
#[test]
fn spawn_next_asserts_the_graph_is_its_pool_slot() {
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        end_with_queues((1, 0));
    }
    crate::services_assert::isolate_test!(isolate_test_ends, ENDED, ENDED_MARKER);
    crate::services_assert::bind_test_check(check);
    let _guard = install();
    import(&[], &[]);
    let graph = new_graph(LinkGraphID::from_base(0), 2, 10);
    queue(graph);
    with(|f| f.graphs.as_mut().expect("fixture graphs").remove(0));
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
