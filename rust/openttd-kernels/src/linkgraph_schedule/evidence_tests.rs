/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Scheduler branches the deterministic save-play games cannot reach.
//!
//! `schedule-oracle.txt` holds the trace of the pinned original's `LinkGraphSchedule` bodies
//! in the game-free fixture `tools/simulation/linkgraph-schedule-reference.cpp`, which
//! `python3 tools/oracle-capture.py linkgraph_schedule` builds at its pinned commit and runs;
//! this test rebuilds the fixture's graph and job shells, their pools and the schedule
//! services around the production entries, and records the same trace entries, whose kinds
//! the oracle header lists.
//!
//! As in the fixture, a worker is synchronous: `start_thread` marks its job completed. Pause
//! control runs through the production session state loop in a modal editor frame, which
//! derives its predicates from the session pause; the tick enters `tick` directly, which makes
//! the network client decision, and the editor frame's other phases are outside this test.
//! The scheduler's pause post runs the production command
//! chain (`command_post::pause`, `command::post` and the session's `CmdPause`) over test-side
//! command, cost, finance and session leaves; its trace entry is recorded where the executed
//! command reports the pause change, as the session pause state it leaves.
use super::*;
use crate::company_type::CompanyID;
use crate::framerate_type::testing::{self as framerate, Effect};
use crate::industrytype::NativeVec;
use crate::linkgraph::{
    job::NativeJob,
    live::{LinkGraph, NativeGraph},
};
use crate::linkgraph_type::DistributionType;
use crate::openttd::PauseModes;
use crate::pool::{NativeOps, PoolConfig, PoolDescriptor, PoolSlot};
use crate::services::{CommandCost, CommandCostStorage, CommandServices};
use crate::settings_type::LinkGraphSettings;
use crate::test_kit::TestPool;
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
/// The fixture's `LinkGraphJob` shell.
struct JobShell {
    index: crate::linkgraph_type::LinkGraphJobID,
    graph: LinkGraphID,
    record: *mut Job,
}

/// Slots per fixture pool.
const SLOTS: usize = 4;

/// The fixture's globals.
struct Fixture {
    trace: Vec<[i32; 3]>,
    graphs: Option<TestPool<LinkGraphID, LinkGraph, c_void>>,
    job_pool: *mut PoolCore,
    jobs: *mut PoolDescriptor,
    /// Whether a job's destruction recycles graph ID 1, as the fixture's `Recycle` does.
    recycle: bool,
    /// The fixture's static `replacement` graph, emplaced by each recycle.
    replacement: *mut GraphShell,
    services: *const Services,
    /// The session's and the command chain's tables, `_current_company` and `_networking`.
    post: *const crate::command_post::Services,
    command: *const CommandServices,
    session: *const crate::session::Services,
    world: *const crate::genworld::WorldServices,
    current_company: CompanyID,
    networking: bool,
}
/// Process-wide, as the probe's globals are; the test holds `GLOBAL_LOCK`.
static FIXTURE: GameState<Fixture> = GameState::new(Fixture {
    trace: Vec::new(),
    graphs: None,
    job_pool: null_mut(),
    jobs: null_mut(),
    recycle: false,
    replacement: null_mut(),
    services: std::ptr::null(),
    post: std::ptr::null(),
    command: std::ptr::null(),
    session: std::ptr::null(),
    world: std::ptr::null(),
    current_company: CompanyID::Begin,
    networking: false,
});
/// No production entry is called while the fixture is borrowed.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn with<R>(f: impl FnOnce(&mut Fixture) -> R) -> R {
    // SAFETY: Serialized by the test lock; the borrow ends with `f`.
    f(unsafe { &mut *FIXTURE.get() })
}
fn graphs() -> *mut PoolDescriptor {
    with(|f| {
        f.graphs
            .as_ref()
            .map_or(null_mut(), TestPool::descriptor_mut)
    })
}
fn jobs() -> *mut PoolDescriptor {
    with(|f| f.jobs)
}

fn observe(entry: [i32; 3]) {
    with(|f| f.trace.push(entry));
}
/// `SLOTS` empty slots, all below the live extent.
fn empty_slots() -> NativeVec<PoolSlot> {
    let empty = PoolSlot {
        shell: null_mut(),
        record: null_mut(),
    };
    NativeVec::from_vec(vec![empty; SLOTS])
}
/// The job pool's leaves: the fixture publishes its jobs in the slots itself, so the scheduler
/// reaches the owner only for its allocation check, which calls none of them.
extern "C" fn unused_allocate(_: *mut c_void, _: usize) -> *mut c_void {
    unreachable!("the fixture publishes its jobs itself")
}
extern "C" fn unused_deallocate(_: *mut c_void, _: *mut c_void, _: usize) {
    unreachable!("the fixture deletes its jobs itself")
}
extern "C" fn unused_set_index(_: *mut c_void, _: *mut c_void, _: usize) {
    unreachable!("the fixture publishes its jobs itself")
}
extern "C" fn unused_destroy(_: *mut c_void, _: *mut c_void) {
    unreachable!("the fixture deletes its jobs itself")
}
extern "C" fn unused_post_destructor(_: *mut c_void, _: usize) {
    unreachable!("the fixture deletes its jobs itself")
}
/// The job pool, `LinkGraphJobPool` with the fixture's `SLOTS` items, as a Rust pool owner, so
/// that the production allocation check runs on it.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn new_job_pool() -> *mut PoolCore {
    let core = Box::into_raw(PoolCore::new(
        PoolConfig {
            max_size: SLOTS,
            growth_step: SLOTS,
            cache: false,
            item_size: 0,
            assertions: false,
        },
        NativeOps {
            context: null_mut(),
            allocate: unused_allocate,
            deallocate: unused_deallocate,
            set_index: unused_set_index,
            destroy: unused_destroy,
            post_destructor: unused_post_destructor,
        },
    ));
    // SAFETY: The fresh owner's descriptor, which nothing else borrows.
    unsafe {
        let view = PoolCore::descriptor(core);
        (*view).slots = empty_slots();
        (*view).first_unused = SLOTS;
    }
    core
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn set_slot(pool: *mut PoolDescriptor, index: u16, value: PoolSlot) {
    unsafe { *(*pool).slots.as_mut_ptr().add(usize::from(index)) = value };
}
fn shells<T>(pool: *mut PoolDescriptor) -> Vec<*mut T> {
    (0..u16::try_from(SLOTS).expect("fixture slot count"))
        .map(|index| slot(pool, index).shell.cast::<T>())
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
/// `LinkGraphJob(graph)`: the lowest free job slot, a record never due.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn new_job(graph: *const GraphShell) -> *mut JobShell {
    // SAFETY: A live fixture graph shell.
    let (graph_index, owner, tag) = unsafe { ((*graph).index, (*graph).owner, (*graph).tag) };
    let mut index = 0;
    while !slot(jobs(), index).shell.is_null() {
        index += 1;
    }
    // The probe's zero-initialised settings.
    let settings = LinkGraphSettings {
        recalc_time: 0,
        recalc_interval: 0,
        distribution_pax: DistributionType::DT_MANUAL,
        distribution_mail: DistributionType::DT_MANUAL,
        distribution_armoured: DistributionType::DT_MANUAL,
        distribution_default: DistributionType::DT_MANUAL,
        accuracy: 0,
        demand_size: 0,
        demand_distance: 0,
        short_path_saturation: 0,
    };
    // SAFETY: `owner` is the graph's live record.
    let record = Box::into_raw(Box::new(crate::linkgraph::job::LinkGraphJob::new(
        unsafe { &*owner },
        graph_index,
        settings,
    )));
    let shell = Box::into_raw(Box::new(JobShell {
        index: crate::linkgraph_type::LinkGraphJobID::from_base(index),
        graph: graph_index,
        record,
    }));
    // SAFETY: The fresh, uniquely owned record.
    unsafe {
        (*record).shell = shell.cast::<NativeJob>();
        (*record).join_date.store(i32::MAX, Ordering::Relaxed);
    }
    set_slot(
        jobs(),
        index,
        PoolSlot {
            shell: shell.cast(),
            record: record.cast(),
        },
    );
    observe([2, index.into(), tag.into()]);
    shell
}
/// `~LinkGraphJob`, which may recycle graph ID 1.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn delete_job(shell: *mut JobShell) {
    // SAFETY: `shell` came from `new_job` and is deleted once.
    let shell = unsafe { Box::from_raw(shell) };
    observe([3, shell.index.base().into(), shell.graph.base().into()]);
    set_slot(
        jobs(),
        shell.index.base(),
        PoolSlot {
            shell: null_mut(),
            record: null_mut(),
        },
    );
    // SAFETY: The shell's own record, removed from the running queue by its caller.
    drop(unsafe { Box::from_raw(shell.record) });
    if with(|f| f.recycle) {
        recycle();
    }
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn set_due(job: *mut JobShell, due: bool) {
    // SAFETY: A live fixture job and its record.
    unsafe {
        (*(*job).record)
            .join_date
            .store(if due { 0 } else { i32::MAX }, Ordering::Relaxed);
    }
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn set_completed(job: *mut JobShell, completed: bool) {
    // SAFETY: A live fixture job and its record.
    unsafe {
        (*(*job).record)
            .completed
            .store(completed, Ordering::Release);
    }
}

/// `lg->index`, the fixture graph shell's pool index.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn graph_index(graph: *const Graph) -> u16 {
    // SAFETY: Production passes a live record whose shell is a fixture graph.
    unsafe { (*(*graph).shell.cast::<GraphShell>()).index.base() }
}
/// `PerformanceMeasurer::SetInactive` (0) or the construction (1) and destruction (2) of the
/// client's `PerformanceMeasurer` around the join.
fn linkgraph_framerate(effect: Effect) {
    match effect {
        Effect::MeasurerSetInactive(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 0, 0]),
        Effect::MeasurerBegin(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 1, 0]),
        Effect::MeasurerEnd(PerformanceElement::PFE_GL_LINKGRAPH) => observe([9, 2, 0]),
        _ => {}
    }
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn destroy_job(job: *mut Job) {
    // SAFETY: Production passes a live record whose shell is a fixture job.
    delete_job(unsafe { (*job).shell.cast::<JobShell>() });
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn new_job_record(graph: *const Graph) -> *mut Job {
    // SAFETY: Production passes a live record whose shell is a fixture graph.
    let shell = new_job(unsafe { (*graph).shell.cast::<GraphShell>() });
    // SAFETY: The fresh fixture job.
    unsafe { (*shell).record }
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn start_thread(job: *mut Job) -> bool {
    // SAFETY: Production passes a live record whose shell is a fixture job.
    let index = unsafe { (*(*job).shell.cast::<JobShell>()).index };
    observe([4, index.base().into(), 0]);
    // SAFETY: As above.
    unsafe { (*job).completed.store(true, Ordering::Release) };
    true
}

/// The fixture's `CommandCost`: success and money.
#[derive(Clone, Copy)]
struct Cost {
    ok: bool,
    money: i64,
}
const SUCCESS: Cost = Cost { ok: true, money: 0 };
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn cost(cost: *const CommandCost) -> Cost {
    // SAFETY: Every cost the chain passes was made by `construct`.
    unsafe { cost.cast::<Cost>().read() }
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn set_cost(target: *mut CommandCost, value: Cost) {
    // SAFETY: As in `cost`.
    unsafe { target.cast::<Cost>().write(value) };
}
extern "C" fn construct(_: *mut CommandCostStorage) -> *mut CommandCost {
    Box::into_raw(Box::new(SUCCESS)).cast()
}
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
unsafe extern "C" fn destroy(target: *mut CommandCost) {
    // SAFETY: Made by `construct` and destroyed once.
    drop(unsafe { Box::from_raw(target.cast::<Cost>()) });
}
extern "C" fn zero(target: *mut CommandCost) {
    set_cost(target, SUCCESS);
}
extern "C" fn error(target: *mut CommandCost, _: u32) {
    set_cost(
        target,
        Cost {
            ok: false,
            ..cost(target)
        },
    );
}
extern "C" fn move_cost(target: *mut CommandCost, source: *mut CommandCost) {
    set_cost(target, cost(source));
}
extern "C" fn success(target: *const CommandCost) -> bool {
    cost(target).ok
}
extern "C" fn money(target: *const CommandCost) -> i64 {
    cost(target).money
}
extern "C" fn current_company() -> u8 {
    with(|f| f.current_company).base()
}
extern "C" fn set_current_company(company: u8) {
    with(|f| f.current_company = CompanyID::from_base(company));
}
extern "C" fn networking() -> bool {
    with(|f| f.networking)
}
extern "C" fn yes() -> bool {
    true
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
extern "C" fn no_finances(_: u8) -> *mut crate::company::Finances {
    null_mut()
}
/// `_settings_game.construction.command_pause_level`: the strictest level, which still
/// admits a server setting command such as `CMD_PAUSE`.
static PAUSE_LEVEL: u8 = crate::command_type::CommandPauseLevel::NoActions.to_underlying();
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
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
extern "C" fn command_post() -> &'static crate::command_post::Services {
    // SAFETY: Installed by the test for its whole run.
    unsafe { &*with(|f| f.post) }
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
/// The executed `CmdPause` reports its change: the trace records whether the session is
/// now paused for the link graph.
extern "C" fn pause_change(_: u8, mode: PauseMode) {
    assert_eq!(
        mode,
        PauseMode::LinkGraph,
        "the scheduler posts only link graph pauses"
    );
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
fn import(schedule: &[*mut GraphShell], running: &[*mut JobShell]) {
    // SAFETY: Live fixture shells.
    let graphs: Vec<*mut Graph> = schedule.iter().map(|&g| unsafe { (*g).owner }).collect();
    // SAFETY: As above.
    let jobs: Vec<*mut Job> = running.iter().map(|&j| unsafe { (*j).record }).collect();
    let queues = Queues {
        schedule: graphs.as_ptr(),
        schedule_len: graphs.len(),
        running: jobs.as_ptr(),
        running_len: jobs.len(),
    };
    // SAFETY: The arrays outlive the call; import copies them.
    unsafe { openttd_rust_schedule_import(&queues) };
}
/// The fixture's `Capture`: both queue lengths, then each queued graph's tag and each
/// running job with its graph.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn capture() {
    let mut queues = std::mem::MaybeUninit::<Queues>::uninit();
    // SAFETY: Writable output, copied below before any scheduler call.
    let queues = unsafe {
        openttd_rust_schedule_export(queues.as_mut_ptr());
        queues.assume_init()
    };
    // SAFETY: The exported spans are live until the next scheduler call.
    let (schedule, running) = unsafe {
        (
            std::slice::from_raw_parts(queues.schedule, queues.schedule_len).to_vec(),
            std::slice::from_raw_parts(queues.running, queues.running_len).to_vec(),
        )
    };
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
        // SAFETY: Running records of live fixture jobs.
        let shell = unsafe { &*(*job).shell.cast::<JobShell>() };
        observe([22, shell.index.base().into(), shell.graph.base().into()]);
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

/// Install the fixture's pools and services, with a two-day `recalc_interval`.
/// Callers must hold `GLOBAL_LOCK` for the lifetime of the returned [`InstallGuard`].
fn install() -> InstallGuard {
    install_with(crate::test_tables::SHARED.not_reached)
}
/// [`install`], with `not_reached` as the shared table's `NOT_REACHED()`.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn install_with(not_reached: crate::services_assert::NotReached) -> InstallGuard {
    // `_settings_game.linkgraph.recalc_interval`: two days.
    let settings: &'static _ = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        recalc_interval: &4,
        command_pause_level: &raw const PAUSE_LEVEL,
        ..crate::settings_type::SettingAddresses::NULL
    }));
    let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
        settings,
        command_post,
        current_company,
        map: crate::map_func::fixture::statics(),
        not_reached,
        ..crate::test_tables::SHARED
    }));
    let (graph_pool, job_pool) = (
        TestPool::<LinkGraphID, LinkGraph, c_void>::new(SLOTS),
        new_job_pool(),
    );
    // SAFETY: The fresh owner.
    let jobs = unsafe { PoolCore::descriptor(job_pool) };
    let graphs: &'static _ = Box::leak(Box::new(crate::linkgraph::live::Services {
        pool: graph_pool.descriptor_slot(),
        index: graph_index,
        ..crate::test_tables::LINK_GRAPHS
    }));
    let job_pool_slot = Box::into_raw(Box::new(job_pool));
    with(|f| {
        f.trace.clear();
        f.graphs = Some(graph_pool);
        f.job_pool = job_pool;
        f.jobs = jobs;
    });
    let schedule: &'static Services = Box::leak(Box::new(Services {
        cargo: std::ptr::null(),
        destroy_job,
        graphs,
        job_pool: job_pool_slot.cast_const(),
        new_job: new_job_record,
        shared,
        start_thread,
    }));
    with(|f| f.services = schedule);
    let guard = InstallGuard {
        schedule,
        job_pool_slot,
    };
    install_session(shared, schedule);
    guard
}
/// The session's and the command chain's leaves: a current company without finances, the
/// fixture's network flag with no server, a modal window, no scripts, no shift press and no
/// desync log, a success cost, and a pause change that is observed.
fn install_session(shared: &'static crate::services::Services, schedule: &'static Services) {
    let finance: &'static _ = Box::leak(Box::new(crate::company::FinanceServices {
        set_current_company,
        networking,
        company_finances: no_finances,
        ..crate::test_tables::FINANCE
    }));
    let costs: &'static _ = Box::leak(Box::new(crate::services::CommandCostServices {
        construct,
        destroy,
        error,
        money,
        move_cost,
        success,
        zero,
        ..crate::test_tables::COMMAND_COSTS
    }));
    let signals: &'static _ = Box::leak(Box::new(crate::signal::SignalServices {
        ..crate::test_tables::SIGNALS
    }));
    let commands: &'static CommandServices = Box::leak(Box::new(CommandServices {
        command_flags: pause_flags,
        command_type: pause_type,
        command_valid,
        finance,
        shared,
        cost: costs,
        signals,
        shift_pressed: no,
        ..crate::test_tables::COMMANDS
    }));
    let post: &'static _ = Box::leak(Box::new(crate::command_post::Services {
        command,
        session,
        ..crate::test_tables::COMMAND_POST
    }));
    let company: &'static _ = Box::leak(Box::new(crate::company::Services {
        finance,
        network_server: no,
        ..crate::test_tables::COMPANY
    }));
    let worlds: &'static _ = Box::leak(Box::new(crate::genworld::WorldServices {
        modal: yes,
        ..crate::test_tables::WORLD
    }));
    let sessions: &'static _ = Box::leak(Box::new(crate::session::Services {
        company,
        shared,
        schedule,
        world,
        state_frame_begin: frame_begin,
        state_frame_end: frame_end,
        scripts_enabled: no,
        pause_change,
        ..crate::test_tables::SESSION
    }));
    with(|f| {
        f.post = post;
        f.command = commands;
        f.session = sessions;
        f.world = worlds;
    });
}
/// After the fixture's `ShiftDates` and `Clear`: each pooled graph's compression and first
/// node dates, then each pooled job's join date and abort flag.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn observe_dates() {
    for graph in shells::<GraphShell>(graphs()) {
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
    for job in shells::<JobShell>(jobs()) {
        // SAFETY: Live fixture jobs and their records; copied before recording.
        let (index, join_date, aborted) = unsafe {
            let record = (*job).record;
            (
                (*job).index,
                (*record).join_date.load(Ordering::Relaxed),
                (*record).aborted.load(Ordering::Acquire),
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
    let first = slot(jobs(), 0).shell.cast::<JobShell>();
    let second = new_job(large);
    set_due(second, true);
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
    // Destruction recycles graph ID 1 and queues it twice.
    import(&[small], &[second]);
    with(|f| f.recycle = true);
    tick(1, 21, false);
    with(|f| f.recycle = false);
    capture();
    let listed = new_job(small);
    let unlisted = new_job(unqueued);
    import(&[small], &[listed]);
    spawn_all(schedule);
    shift_dates(schedule, EconomyDate::from_base(-17));
    clear();
    observe_dates();
    capture();
    // Clear must not delete the jobs.
    for job in [listed, unlisted] {
        // SAFETY: A live fixture job.
        assert_eq!(
            slot(jobs(), unsafe { (*job).index.base() }).shell,
            job.cast::<c_void>()
        );
    }
    (
        with(|f| std::mem::take(&mut f.trace)),
        [small, large, unqueued],
    )
}

/// Unpublishes the fixture's five global tables before clearing and dropping its pools, so
/// `FIXTURE` retains no dangling table or pool pointer once the test ends by return or panic.
/// Returned by [`install`] and [`install_with`]; callers must keep `GLOBAL_LOCK` held through drop.
#[must_use]
struct InstallGuard {
    schedule: &'static Services,
    job_pool_slot: *mut *mut PoolCore,
}
impl Drop for InstallGuard {
    #[expect(
        unsafe_code,
        reason = "reclaims the owned job_pool_slot and job PoolCore after unpublishing all global tables"
    )]
    fn drop(&mut self) {
        let (_graphs, job_pool) = with(|f| {
            // Unpublish all five tables before clearing or dropping either pool.
            f.services = std::ptr::null();
            f.post = std::ptr::null();
            f.command = std::ptr::null();
            f.session = std::ptr::null();
            f.world = std::ptr::null();
            f.jobs = null_mut();
            (
                f.graphs.take(),
                std::mem::replace(&mut f.job_pool, null_mut()),
            )
        });
        if !self.job_pool_slot.is_null() {
            // SAFETY: `install_with` allocated `job_pool_slot` via `Box::into_raw`, all global
            // table references to it were cleared above, and `GLOBAL_LOCK` serializes access.
            drop(unsafe { Box::from_raw(self.job_pool_slot) });
            self.job_pool_slot = null_mut();
        }
        if !job_pool.is_null() {
            // SAFETY: `install_with` allocated `job_pool` via `Box::into_raw`, all global table
            // references to it were cleared above, and `GLOBAL_LOCK` serializes access.
            drop(unsafe { Box::from_raw(job_pool) });
        }
    }
}

/// A test that panics after `install` leaves no table or pool published.
#[test]
fn a_panic_after_install_unpublishes_the_tables() {
    const AFTER_INSTALL: &str = "a failed check after install";
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let published = std::cell::Cell::new(false);
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = install();
        published.set(with(|f| {
            !f.services.is_null()
                && !f.post.is_null()
                && !f.command.is_null()
                && !f.session.is_null()
                && !f.world.is_null()
                && f.graphs.is_some()
                && !f.jobs.is_null()
                && !f.job_pool.is_null()
        }));
        std::panic::panic_any(AFTER_INSTALL);
    }));
    assert!(published.get(), "install published all five tables");
    let payload = unwound.expect_err("the test body unwinds");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&AFTER_INSTALL));
    assert!(with(|f| {
        f.services.is_null()
            && f.post.is_null()
            && f.command.is_null()
            && f.session.is_null()
            && f.world.is_null()
            && f.graphs.is_none()
            && f.jobs.is_null()
            && f.job_pool.is_null()
    }));
}

#[test]
fn schedule_trace_matches_original() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    for job in shells::<JobShell>(jobs()) {
        delete_job(job);
    }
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

/// Both queue lengths, as the LGRS export reads them.
#[allow(
    unsafe_code,
    reason = "reads or writes the fixture's native shells, records, pools or statics in place"
)]
fn queue_lengths() -> (usize, usize) {
    let mut queues = std::mem::MaybeUninit::<Queues>::uninit();
    // SAFETY: Writable output; only the lengths are read.
    let queues = unsafe {
        openttd_rust_schedule_export(queues.as_mut_ptr());
        queues.assume_init()
    };
    (queues.schedule_len, queues.running_len)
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
    if crate::services_assert::isolate_test_ends(
        "linkgraph_schedule::evidence_tests::queue_asserts_the_graph_is_its_pool_slot",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    if crate::services_assert::isolate_test_ends(
        "linkgraph_schedule::evidence_tests::pool_get_asserts_the_extent",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    if crate::services_assert::isolate_test_ends(
        "linkgraph_schedule::evidence_tests::spawn_next_asserts_the_graph_is_its_pool_slot",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        if with(|f| f.trace.iter().any(|entry| entry[0] == 2)) {
            eprintln!("a job was made before NOT_REACHED");
            std::process::exit(1);
        }
        end_with_queues((0, 0));
    }
    extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("no assertion fails before NOT_REACHED");
    }
    if crate::services_assert::isolate_test_ends(
        "linkgraph_schedule::evidence_tests::spawn_next_without_a_free_job_is_not_reached",
        ENDED,
        ENDED_MARKER,
    ) {
        return;
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let guard = install_with(not_reached);
    let schedule = guard.schedule;
    // SAFETY: The leaked shared table and this thread's map statics live through the child.
    unsafe { crate::services_assert::bind_test_policy(check, schedule.shared) };
    import(&[], &[]);
    let graph = new_graph(LinkGraphID::from_base(0), 2, 10);
    queue(graph);
    // Every job slot is in use.
    // SAFETY: The fixture's live job pool descriptor.
    unsafe { (*jobs()).items = SLOTS };
    tick(0, 21, false);
    unreachable!("NOT_REACHED ends the child");
}
