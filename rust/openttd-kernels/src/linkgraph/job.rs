/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `linkgraphjob.h` and `linkgraphjob.cpp`: declaration and definition of link graph job classes
//! used for cargo distribution.
//!
//! Safety contract: a job is a live item of [`JOB_POOL`] from its constructor to its deletion,
//! which joins the worker first ([`LinkGraphJob::join_thread`]). Between spawn and join the
//! worker borrows only the job's private graph snapshot, which nothing writes, and its own
//! annotations; it reaches the record's other members through the raw pointer, one field at a
//! time, and its atomic flags synchronize cancellation and the completion hint with the game
//! thread. The game thread forms no reference to a whole record before the join.

use super::live::LinkGraph;
use crate::cargo_flow::FlowStatMap;
use crate::cargotype::CargoClasses;
use crate::linkgraph_type::{LinkGraphID, LinkGraphJobID, NodeID};
use crate::pool::{RecordPool, pool_record};
use crate::services_assert::native_assert;
use crate::settings_type::LinkGraphSettings;
use crate::timer_game_common::economy_date;
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread::JoinHandle;

/// A node's planned flows, as the job publishes them for the game thread.
pub(crate) struct JobNode {
    /// `NodeAnnotation::flows`: planned flows to other nodes.
    pub(crate) flows: *mut FlowStatMap,
}

/// Class for calculation jobs to be run on link graphs.
pub(crate) struct LinkGraphJob {
    /// `PoolItem::index`: the job's slot.
    pub(crate) index: LinkGraphJobID,
    /// Link graph to by analyzed. Is copied when job is started and mustn't be modified later.
    pub(crate) graph: *mut LinkGraph,
    /// Copy of `_settings_game.linkgraph` at spawn time.
    pub(crate) settings: LinkGraphSettings,
    /// Thread the job is running in or `None` if it's running in the main thread.
    pub(crate) thread: Option<JoinHandle<()>>,
    /// Date when the job is to be joined. The date cheat can shift it while the worker runs, so
    /// every access is atomic but the loader's, which precedes the worker.
    pub(crate) join_date: AtomicI32,
    /// Each node's planned flows, published after the last handler.
    pub(crate) nodes: Vec<JobNode>,
    /// Each edge's planned flow, in node and edge order, published after the last handler.
    pub(crate) edge_flows: Vec<u32>,
    /// Is the job still running. This is accessed by multiple threads and reads may be stale.
    pub(crate) completed: AtomicBool,
    /// Has the job been aborted. This is accessed by multiple threads and reads may be stale.
    pub(crate) aborted: AtomicBool,
}

pool_record!(LinkGraphJob, LinkGraphJobID(u16), "LinkGraphJob", 32);

/// `_link_graph_job_pool`: the actual pool with link graph jobs.
pub(crate) static JOB_POOL: RecordPool<LinkGraphJob> = RecordPool::new();

/// `_link_graph_job_pool.CleanPool()`: `delete` each job, whose destructor joins its thread and,
/// as the pool is cleaning, publishes nothing. Every join comes before the first job goes.
pub(crate) fn clean_pool() {
    for job in JOB_POOL.iter() {
        LinkGraphJob::join_thread(job);
    }
    JOB_POOL.clean();
}

/// [`clean_pool`], for the job pool's place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_linkgraph_job_pool_clean() {
    clean_pool();
}

impl Drop for JobNode {
    #[allow(unsafe_code, reason = "frees the map the node owns")]
    fn drop(&mut self) {
        // SAFETY: Each node owns one map, released after the worker join.
        drop(unsafe { Box::from_raw(self.flows) });
    }
}

impl Drop for LinkGraphJob {
    #[allow(unsafe_code, reason = "frees the graph snapshot the job owns")]
    fn drop(&mut self) {
        // The nodes' flows go before the graph snapshot they were computed from.
        drop(std::mem::take(&mut self.nodes));
        drop(std::mem::take(&mut self.edge_flows));
        // SAFETY: The constructor gave the job this snapshot, which nothing else owns.
        drop(unsafe { Box::from_raw(self.graph) });
    }
}

impl LinkGraphJob {
    /// `LinkGraphJob()`: bare constructor, only for save/load. `link_graph`, `join_date` and
    /// actually settings have to be brutally const-casted in order to populate them.
    pub(crate) fn new_empty(index: LinkGraphJobID, settings: LinkGraphSettings) -> Self {
        Self::with(
            index,
            LinkGraph::new_empty(),
            settings,
            EconomyTime::INVALID_DATE,
        )
    }

    /// `LinkGraphJob(const LinkGraph &orig)`: create a link graph job from a link graph. The link
    /// graph will be copied so that the calculations don't interfere with the normal operations
    /// on the original. The job is immediately started.
    pub(crate) fn new(
        index: LinkGraphJobID,
        orig: &LinkGraph,
        settings: LinkGraphSettings,
    ) -> Self {
        /* Copying the link graph here also copies its index member.
         * This is on purpose. */
        let join_date =
            economy_date() + i32::from(settings.recalc_time) / EconomyTime::SECONDS_PER_DAY;
        Self::with(index, orig.clone(), settings, join_date)
    }

    fn with(
        index: LinkGraphJobID,
        link_graph: LinkGraph,
        settings: LinkGraphSettings,
        join_date: EconomyDate,
    ) -> Self {
        Self {
            index,
            graph: Box::into_raw(Box::new(link_graph)),
            settings,
            thread: None,
            join_date: AtomicI32::new(join_date.base()),
            nodes: Vec::new(),
            edge_flows: Vec::new(),
            completed: AtomicBool::new(false),
            aborted: AtomicBool::new(false),
        }
    }
}

/// The members the scheduler and the worker call. Each takes the job as a raw pointer and
/// projects the one member it touches: the worker writes `nodes` and `edge_flows` of the same
/// record, so no reference to the whole record is formed while a worker may hold it. The
/// join date's load and store are relaxed: the original gives the member no ordering, and a
/// relaxed load is a plain load on every target.
impl LinkGraphJob {
    /// `LinkGraphJob::IsJobCompleted`: check if job has actually finished.
    /// This is allowed to spuriously return an incorrect value.
    #[allow(unsafe_code, reason = "projects one member of a live job record")]
    pub(crate) fn is_job_completed(job: *const Self) -> bool {
        // SAFETY: The module's contract: a live job; only its atomic member is referenced.
        unsafe { &(*job).completed }.load(Ordering::Acquire)
    }

    /// `LinkGraphJob::IsJobAborted`: check if job has been aborted.
    /// This is allowed to spuriously return false incorrectly, but is not allowed to
    /// incorrectly return true.
    #[allow(unsafe_code, reason = "projects one member of a live job record")]
    pub(crate) fn is_job_aborted(job: *const Self) -> bool {
        // SAFETY: As in `is_job_completed`.
        unsafe { &(*job).aborted }.load(Ordering::Acquire)
    }

    /// `LinkGraphJob::AbortJob`: abort job.
    /// The job may exit early at the next available opportunity.
    /// After this method has been called the state of the job is undefined, and the only valid
    /// operation is to join the thread and discard the job data.
    #[allow(unsafe_code, reason = "projects one member of a live job record")]
    pub(crate) fn abort_job(job: *const Self) {
        // SAFETY: As in `is_job_completed`.
        unsafe { &(*job).aborted }.store(true, Ordering::Release);
    }

    /// `LinkGraphJob::IsScheduledToBeJoined`: check if job is supposed to be finished.
    /// Returns true if job should be finished by now, false if not.
    pub(crate) fn is_scheduled_to_be_joined(job: *const Self) -> bool {
        Self::join_date(job) <= economy_date()
    }

    /// `LinkGraphJob::JoinDate`: get the date when the job should be finished.
    #[allow(unsafe_code, reason = "projects one member of a live job record")]
    pub(crate) fn join_date(job: *const Self) -> EconomyDate {
        // SAFETY: As in `is_job_completed`.
        EconomyDate::from_base(unsafe { &(*job).join_date }.load(Ordering::Relaxed))
    }

    /// `LinkGraphJob::ShiftJoinDate`: change the join date on date cheating.
    /// `interval` is the number of days to add. Every writer holds the game-state mutex, so
    /// nothing is lost between the load and the store.
    #[allow(unsafe_code, reason = "projects one member of a live job record")]
    pub(crate) fn shift_join_date(job: *const Self, interval: EconomyDate) {
        // SAFETY: As in `is_job_completed`.
        let join_date = unsafe { &(*job).join_date };
        join_date.store(
            (EconomyDate::from_base(join_date.load(Ordering::Relaxed)) + interval).base(),
            Ordering::Relaxed,
        );
    }

    /// `LinkGraphJob::Cargo`: get the cargo of the underlying link graph.
    #[allow(unsafe_code, reason = "reads the job's private graph snapshot")]
    pub(crate) fn cargo(job: *const Self) -> crate::cargo_type::CargoType {
        // SAFETY: The module's contract: the snapshot is live and nothing writes it.
        unsafe { (*(&raw const (*job).graph).read()).cargo() }
    }

    /// `LinkGraphJob::LinkGraphIndex`: get the ID of the underlying link graph, which its
    /// snapshot copied.
    #[expect(unsafe_code, reason = "reads the job's private graph snapshot")]
    pub(crate) fn link_graph_index(job: *const Self) -> LinkGraphID {
        // SAFETY: The module's contract: the snapshot is live and nothing writes it.
        unsafe { (*(&raw const (*job).graph).read()).index }
    }

    /// `thread.joinable()`: whether `job` has a worker that nothing has joined, finished or not.
    #[expect(unsafe_code, reason = "reads one member of a live job record")]
    pub(crate) fn has_thread(job: *const Self) -> bool {
        // SAFETY: The module's contract: a live job, whose worker never touches this member.
        unsafe { &(*job).thread }.is_some()
    }

    /// Store the handle of the worker that runs `job`, which has none.
    #[expect(unsafe_code, reason = "writes one member of a live job record")]
    pub(crate) fn set_thread(job: *mut Self, thread: JoinHandle<()>) {
        // SAFETY: The module's contract: a live job, whose worker never reads this member.
        unsafe { (*job).thread = Some(thread) };
    }

    /// `LinkGraphJob::JoinThread`: join the calling thread with this job's thread if threading
    /// is enabled.
    #[expect(unsafe_code, reason = "takes one member of a live job record")]
    pub(crate) fn join_thread(job: *mut Self) {
        // SAFETY: As in `set_thread`; the reference to the member ends before the join.
        let thread = unsafe { (*job).thread.take() };
        if let Some(thread) = thread {
            thread.join().expect("a worker that panics ends the game");
        }
    }
}

/// `LinkGraphJob::DemandAnnotation`: demand between two nodes.
#[derive(Clone, Copy, Default)]
pub(crate) struct DemandAnnotation {
    /// Transport demand between the nodes.
    pub(crate) demand: u32,
    /// Demand over this edge that hasn't been satisfied yet.
    pub(crate) unsatisfied_demand: u32,
}

/// `LinkGraphJob::EdgeAnnotation`: annotation for a link graph edge.
pub(crate) struct EdgeAnnotation<'g> {
    /// Reference to the edge that is annotated.
    pub(crate) base: &'g super::live::BaseEdge,
    /// Planned flow over this edge.
    flow: u32,
}

impl<'g> EdgeAnnotation<'g> {
    fn new(base: &'g super::live::BaseEdge) -> Self {
        Self { base, flow: 0 }
    }

    /// `EdgeAnnotation::Flow`: get the total flow on the edge.
    pub(crate) fn flow(&self) -> u32 {
        self.flow
    }

    /// `EdgeAnnotation::AddFlow`: add some flow.
    pub(crate) fn add_flow(&mut self, flow: u32) {
        self.flow = self.flow.wrapping_add(flow);
    }

    /// `EdgeAnnotation::RemoveFlow`: remove some flow.
    pub(crate) fn remove_flow(&mut self, flow: u32) {
        native_assert!(flow <= self.flow);
        self.flow = self.flow.wrapping_sub(flow);
    }
}

/// `LinkGraphJob::NodeAnnotation`: annotation for a link graph node.
pub(crate) struct NodeAnnotation<'g> {
    /// Reference to the node that is annotated.
    pub(crate) base: &'g super::live::BaseNode,
    /// Amount of supply that hasn't been distributed yet.
    pub(crate) undelivered_supply: u32,
    /// Paths through this node, sorted so that those with flow == 0 are in the back.
    pub(crate) paths: VecDeque<PathRef>,
    /// Planned flows to other nodes.
    pub(crate) flows: FlowStatMap,
    /// Annotations for all edges originating at this node.
    pub(crate) edges: Vec<EdgeAnnotation<'g>>,
    /// Annotations for the demand to all other nodes.
    demands: Vec<DemandAnnotation>,
}

impl<'g> NodeAnnotation<'g> {
    fn new(node: &'g super::live::BaseNode, size: usize) -> Self {
        let mut edges = Vec::with_capacity(node.edges.len());
        for e in &node.edges {
            edges.push(EdgeAnnotation::new(e));
        }
        Self {
            base: node,
            undelivered_supply: node.supply,
            paths: VecDeque::new(),
            flows: FlowStatMap::default(),
            edges,
            demands: vec![DemandAnnotation::default(); size],
        }
    }

    /// `NodeAnnotation::operator[]`: the position of the edge starting at this node and ending
    /// at `to`.
    pub(crate) fn edge_position(&self, to: NodeID) -> usize {
        let it = self
            .edges
            .iter()
            .position(|e| e.base.dest_node == to)
            .unwrap_or(self.edges.len());
        native_assert!(it != self.edges.len());
        it
    }

    /// `NodeAnnotation::operator[]`: retrieve an edge starting at this node.
    pub(crate) fn edge(&self, to: NodeID) -> &EdgeAnnotation<'g> {
        &self.edges[self.edge_position(to)]
    }

    /// `NodeAnnotation::DemandTo`: get the transport demand between end the points of the edge.
    pub(crate) fn demand_to(&self, to: NodeID) -> u32 {
        self.demands[usize::from(to.base())].demand
    }

    /// `NodeAnnotation::UnsatisfiedDemandTo`: get the transport demand that hasn't been
    /// satisfied by flows, yet.
    pub(crate) fn unsatisfied_demand_to(&self, to: NodeID) -> u32 {
        self.demands[usize::from(to.base())].unsatisfied_demand
    }

    /// `NodeAnnotation::SatisfyDemandTo`: satisfy some demand.
    pub(crate) fn satisfy_demand_to(&mut self, to: NodeID, demand: u32) {
        let annotation = &mut self.demands[usize::from(to.base())];
        native_assert!(demand <= annotation.unsatisfied_demand);
        annotation.unsatisfied_demand = annotation.unsatisfied_demand.wrapping_sub(demand);
    }

    /// `NodeAnnotation::DeliverSupply`: deliver some supply, adding demand to the respective
    /// edge.
    pub(crate) fn deliver_supply(&mut self, to: NodeID, amount: u32) {
        self.undelivered_supply = self.undelivered_supply.wrapping_sub(amount);
        let annotation = &mut self.demands[usize::from(to.base())];
        annotation.demand = annotation.demand.wrapping_add(amount);
        annotation.unsatisfied_demand = annotation.unsatisfied_demand.wrapping_add(amount);
    }
}

/// A `Path *`: the position of a path in the job's [`Paths`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PathRef(usize);

/// A leg of a path in the link graph. Paths can form trees by being "forked".
#[derive(Clone, Copy)]
pub(crate) struct Path {
    /// Sum(distance of all legs up to this one).
    pub(crate) distance: u32,
    /// This capacity is min(capacity) fom all edges.
    pub(crate) capacity: u32,
    /// This capacity is min(edge.capacity - edge.flow) for the current run of Dijkstra.
    pub(crate) free_capacity: i32,
    /// Flow the current run of the mcf solver assigns.
    flow: u32,
    /// Link graph node this leg passes.
    node: NodeID,
    /// Link graph node this path originates from.
    origin: NodeID,
    /// Number of child legs that have been forked from this path.
    num_children: u32,
    /// Parent leg of this one.
    parent: Option<PathRef>,
    /// `CapacityAnnotation::cached_annotation`: the capacity ratio `UpdateAnnotation` last
    /// stored, which a distance annotation leaves unused.
    pub(crate) cached_annotation: i32,
}

/*
 * Some boundaries to clamp against in order to avoid integer overflows.
 */
const PATH_CAP_MULTIPLIER: i32 = 16;
const PATH_CAP_MIN_FREE: i32 = (i32::MIN + 1) / PATH_CAP_MULTIPLIER;
const PATH_CAP_MAX_FREE: i32 = (i32::MAX - 1) / PATH_CAP_MULTIPLIER;

impl Path {
    /// `Path::Path`: create a leg of a path in the link graph. `n` is the ID of the link graph
    /// node this path passes; if `source` is true, this is the first leg of the path.
    pub(crate) fn new(n: NodeID, source: bool) -> Self {
        Self {
            distance: if source { 0 } else { u32::MAX },
            capacity: if source { u32::MAX } else { 0 },
            free_capacity: if source { i32::MAX } else { i32::MIN },
            flow: 0,
            node: n,
            origin: if source { n } else { NodeID::INVALID_NODE },
            num_children: 0,
            parent: None,
            cached_annotation: 0,
        }
    }

    /// `Path::GetNode`: get the node this leg passes.
    pub(crate) fn get_node(&self) -> NodeID {
        self.node
    }

    /// `Path::GetOrigin`: get the overall origin of the path.
    pub(crate) fn get_origin(&self) -> NodeID {
        self.origin
    }

    /// `Path::GetParent`: get the parent leg of this one.
    pub(crate) fn get_parent(&self) -> Option<PathRef> {
        self.parent
    }

    /// `Path::GetFreeCapacity`: get the free capacity of the path.
    pub(crate) fn get_free_capacity(&self) -> i32 {
        self.free_capacity
    }

    /// `Path::GetCapacityRatio(int free, uint total)`: get ratio of free * 16 (so that we get
    /// fewer 0) / max(total capacity, 1) (so that we don't divide by 0).
    pub(crate) fn get_capacity_ratio_of(free: i32, total: u32) -> i32 {
        let free = crate::math::clamp(free, PATH_CAP_MIN_FREE, PATH_CAP_MAX_FREE);
        // The int numerator converts to uint against the uint divisor.
        (free.wrapping_mul(PATH_CAP_MULTIPLIER).cast_unsigned() / total.max(1)).cast_signed()
    }

    /// `Path::GetCapacityRatio()`: get capacity ratio of this path.
    pub(crate) fn get_capacity_ratio(&self) -> i32 {
        Self::get_capacity_ratio_of(self.free_capacity, self.capacity)
    }

    /// `Path::ReduceFlow`: reduce the flow on this leg only by the specified amount.
    pub(crate) fn reduce_flow(&mut self, f: u32) {
        self.flow = self.flow.wrapping_sub(f);
    }

    /// `Path::AddFlow(uint f)`: increase the flow on this leg only by the specified amount.
    pub(crate) fn add_flow_here(&mut self, f: u32) {
        self.flow = self.flow.wrapping_add(f);
    }

    /// `Path::GetFlow`: get the flow on this leg.
    pub(crate) fn get_flow(&self) -> u32 {
        self.flow
    }

    /// `Path::GetNumChildren`: get the number of "forked off" child legs of this one.
    pub(crate) fn get_num_children(&self) -> u32 {
        self.num_children
    }
}

/// The paths of a job's run, which the original allocates one by one. A [`PathRef`] names one
/// as a `Path *` does. Only annotations and node IDs order paths, so no position is observable.
pub(crate) struct Paths {
    entries: Vec<Path>,
    free: Vec<PathRef>,
}

impl Paths {
    /// `Path::invalid_path`: static instance of an invalid path, created with the paths.
    pub(crate) const INVALID_PATH: PathRef = PathRef(0);

    fn new() -> Self {
        Self {
            entries: vec![Path::new(NodeID::INVALID_NODE, true)],
            free: Vec::new(),
        }
    }

    /// `new Path(...)`.
    pub(crate) fn alloc(&mut self, path: Path) -> PathRef {
        if let Some(id) = self.free.pop() {
            self.entries[id.0] = path;
            id
        } else {
            self.entries.push(path);
            PathRef(self.entries.len() - 1)
        }
    }

    /// `delete path`.
    pub(crate) fn delete(&mut self, id: PathRef) {
        self.free.push(id);
    }

    /// `Path::Detach`: detach this path from its parent.
    pub(crate) fn detach(&mut self, this: PathRef) {
        if let Some(parent) = self[this].parent {
            self[parent].num_children -= 1;
            self[this].parent = None;
        }
    }

    /// `Path::Fork`: add this path as a new child to the given base path, thus making this path
    /// a "fork" of the base path. `cap` is the maximum capacity of the new leg, `free_cap` its
    /// remaining free capacity and `dist` its distance.
    pub(crate) fn fork(
        &mut self,
        this: PathRef,
        base: PathRef,
        cap: u32,
        free_cap: i32,
        dist: u32,
    ) {
        let b = self[base];
        let path = &mut self[this];
        path.capacity = b.capacity.min(cap);
        path.free_capacity = b.free_capacity.min(free_cap);
        path.distance = b.distance.wrapping_add(dist);
        native_assert!(path.distance > 0);
        if path.parent != Some(base) {
            self.detach(this);
            self[this].parent = Some(base);
            self[base].num_children += 1;
        }
        self[this].origin = b.origin;
    }
}

impl std::ops::Index<PathRef> for Paths {
    type Output = Path;
    fn index(&self, index: PathRef) -> &Path {
        &self.entries[index.0]
    }
}

impl std::ops::IndexMut<PathRef> for Paths {
    fn index_mut(&mut self, index: PathRef) -> &mut Path {
        &mut self.entries[index.0]
    }
}

/// `LinkGraphJob &job` as the handlers receive it on the worker: the immutable graph snapshot
/// and settings, the annotations and paths the worker owns for the run, and the record's
/// abort flag. What the original reads of the live game is observed at worker entry.
pub(crate) struct Job<'g> {
    /// Link graph to by analyzed.
    link_graph: &'g LinkGraph,
    /// Copy of `_settings_game.linkgraph` at spawn time.
    settings: LinkGraphSettings,
    /// Date when the job is to be joined, loaded once at worker entry.
    join_date: EconomyDate,
    /// The classes of the job's cargo, observed at worker entry.
    pub(crate) cargo_classes: CargoClasses,
    /// The map's dimensions, observed at worker entry.
    pub(crate) map_max_x: u32,
    /// As above.
    pub(crate) map_max_y: u32,
    /// Extra node data necessary for link graph calculation.
    pub(crate) nodes: Vec<NodeAnnotation<'g>>,
    /// The paths the handlers allocate.
    pub(crate) paths: Paths,
    /// The job record, whose abort flag the handlers test.
    record: *const LinkGraphJob,
}

impl<'g> Job<'g> {
    /// `LinkGraphJob::Init`: initialize the link graph job: resize nodes and edges and populate
    /// them. This is done after the constructor so that we can do it in the calculation thread
    /// without delaying the main game.
    pub(crate) fn init(&mut self) {
        let size = usize::from(self.size().base());
        self.nodes.reserve(size);
        for i in 0..size {
            self.nodes.push(NodeAnnotation::new(
                &self.link_graph.nodes[i],
                usize::from(self.link_graph.size().base()),
            ));
        }
    }

    /// `LinkGraphJob::IsJobAborted`: check if job has been aborted.
    /// This is allowed to spuriously return false incorrectly, but is not allowed to
    /// incorrectly return true.
    pub(crate) fn is_job_aborted(&self) -> bool {
        LinkGraphJob::is_job_aborted(self.record)
    }

    /// `LinkGraphJob::JoinDate`: get the date when the job should be finished.
    pub(crate) fn join_date(&self) -> EconomyDate {
        self.join_date
    }

    /// `LinkGraphJob::Settings`: get the link graph settings for this component.
    pub(crate) fn settings(&self) -> &LinkGraphSettings {
        &self.settings
    }

    /// `LinkGraphJob::Size`: get the size of the underlying link graph.
    pub(crate) fn size(&self) -> NodeID {
        self.link_graph.size()
    }

    /// `LinkGraphJob::LastCompression`: get the date when the underlying link graph was last
    /// compressed.
    pub(crate) fn last_compression(&self) -> EconomyDate {
        self.link_graph.last_compression()
    }

    /// `LinkGraphJob::operator[]`: get a node abstraction with the specified id.
    pub(crate) fn node(&mut self, num: NodeID) -> &mut NodeAnnotation<'g> {
        &mut self.nodes[usize::from(num.base())]
    }
}

impl Path {
    /// `Path::AddFlow(uint new_flow, LinkGraphJob &job, uint max_saturation)`: push some flow
    /// along a path and register the path in the nodes it passes if successful. Returns the
    /// amount of flow actually pushed.
    pub(crate) fn add_flow(
        this: PathRef,
        mut new_flow: u32,
        job: &mut Job,
        max_saturation: u32,
    ) -> u32 {
        let path = job.paths[this];
        if let Some(parent) = path.parent {
            let parent_node = job.paths[parent].node;
            let edge = job.node(parent_node).edge_position(path.node);
            if max_saturation != u32::MAX {
                let e = &job.node(parent_node).edges[edge];
                let usable_cap = e.base.capacity.wrapping_mul(max_saturation) / 100;
                if usable_cap > e.flow() {
                    new_flow = new_flow.min(usable_cap - e.flow());
                } else {
                    return 0;
                }
            }
            new_flow = Self::add_flow(parent, new_flow, job, max_saturation);
            if job.paths[this].flow == 0 && new_flow > 0 {
                job.node(parent_node).paths.push_front(this);
            }
            job.node(parent_node).edges[edge].add_flow(new_flow);
        }
        job.paths[this].add_flow_here(new_flow);
        new_flow
    }
}

/// `LinkGraphSchedule::Run`: run all handlers for the given job, then mark it completed. The
/// worker observes the cargo's classes and the map's dimensions at its entry and passes them;
/// it reads neither the live cargo table nor the map while the game runs beside it.
///
/// # Safety
/// `job` is a live job whose worker this is, between spawn and join.
#[allow(unsafe_code, reason = "the module's contract over the worker's job")]
pub(crate) unsafe fn run(
    job: *mut LinkGraphJob,
    cargo_classes: CargoClasses,
    map_max_x: u32,
    map_max_y: u32,
) {
    // SAFETY: The module's contract: the snapshot and the settings stay unchanged and live
    // until the join, and these are the only members of the record the worker borrows; the
    // abort flag is loaded separately, atomically.
    let (link_graph, settings) = unsafe {
        (
            &*(&raw const (*job).graph).read(),
            (&raw const (*job).settings).read(),
        )
    };
    // The test before the first handler, `Init`; the worker's date load follows it.
    if LinkGraphJob::is_job_aborted(job) {
        return;
    }
    // FlowMapper reads `JoinDate()` for each node; the worker loads it once here.
    let join_date = LinkGraphJob::join_date(job);
    let mut job_view = Job {
        link_graph,
        settings,
        join_date,
        cargo_classes,
        map_max_x,
        map_max_y,
        nodes: Vec::new(),
        paths: Paths::new(),
        record: job,
    };
    job_view.init();
    let handlers: [fn(&mut Job); 5] = [
        |job| {
            super::DemandCalculator::new(job);
        },
        |job| {
            super::MCF1stPass::new(job);
        },
        |job| super::FlowMapper::new(false).run(job),
        |job| {
            super::MCF2ndPass::new(job);
        },
        |job| super::FlowMapper::new(true).run(job),
    ];
    for handler in handlers {
        if job_view.is_job_aborted() {
            return;
        }
        handler(&mut job_view);
    }

    // The worker publishes the flows the game thread reads after the join.
    let mut edge_flows = Vec::new();
    let mut nodes = Vec::with_capacity(job_view.nodes.len());
    for node in job_view.nodes {
        edge_flows.extend(node.edges.iter().map(EdgeAnnotation::flow));
        nodes.push(JobNode {
            flows: Box::into_raw(Box::new(node.flows)),
        });
    }
    // SAFETY: The module's contract: the game thread reads these members only after the join.
    unsafe {
        (&raw mut (*job).nodes).write(nodes);
        (&raw mut (*job).edge_flows).write(edge_flows);
    }

    /*
     * Readers of this variable in another thread may see an out of date value.
     * However this is OK as this will only happen just as a job is completing,
     * and the real synchronisation is provided by the thread join operation.
     * In the worst case the main thread will be paused for longer than
     * strictly necessary before joining.
     * This is just a hint variable to avoid performing the join excessively
     * early and blocking the main thread.
     */
    // SAFETY: The atomic member.
    unsafe { &(*job).completed }.store(true, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargotype::CargoClass;
    use crate::linkgraph_type::{DistributionType, EdgeUpdateMode, EdgeUpdateModes};
    use crate::station_type::StationID;
    use crate::tile_type::TileIndex;

    #[test]
    #[expect(unsafe_code, reason = "builds and runs a job record")]
    fn worker_uses_private_inputs_and_prestart_abort_publishes_no_result() {
        // The two-station expectation is the pinned computation ABI fixture's
        // 10 units from station 12 to station 24, over one 20-unit link.
        for abort in [false, true] {
            let mut graph = LinkGraph::new_empty();
            let mut settings = LinkGraphSettings {
                recalc_time: 60,
                recalc_interval: 4,
                distribution_pax: DistributionType::DT_ASYMMETRIC,
                distribution_mail: DistributionType::DT_ASYMMETRIC,
                distribution_armoured: DistributionType::DT_ASYMMETRIC,
                distribution_default: DistributionType::DT_ASYMMETRIC,
                accuracy: 2,
                demand_size: 100,
                demand_distance: 100,
                short_path_saturation: 80,
            };
            graph.cargo = crate::cargo_type::CargoType::from_base(0);
            graph.init(2);
            graph.nodes[0].supply = 10;
            graph.nodes[0].station = StationID::from_base(12);
            graph.nodes[0].xy = TileIndex::from_base(129);
            graph.nodes[1].demand = 1;
            graph.nodes[1].station = StationID::from_base(24);
            graph.nodes[1].xy = TileIndex::from_base(132);
            graph.nodes[0].add_edge(
                NodeID::from_base(1),
                20,
                0,
                0,
                EdgeUpdateModes::from_element(EdgeUpdateMode::Unrestricted),
            );
            let job = Box::into_raw(Box::new(LinkGraphJob::new(
                LinkGraphJobID::from_base(0),
                &graph,
                settings,
            )));
            unsafe {
                (*job).join_date.store(59, Ordering::Relaxed);
                (*job).aborted.store(abort, Ordering::Release);
            }
            // Live graph growth/destruction and later settings changes cannot invalidate a
            // worker's graph, edge or settings snapshot.
            graph.nodes[0].supply = 999;
            graph.nodes.resize_with(200, || {
                super::super::live::BaseNode::new(
                    TileIndex::from_base(0),
                    StationID::from_base(0),
                    0,
                )
            });
            drop(graph);
            settings.distribution_pax = DistributionType::DT_MANUAL;
            let address = job as usize;
            std::thread::spawn(move || unsafe {
                run(
                    address as *mut LinkGraphJob,
                    CargoClasses::from_element(CargoClass::Passengers),
                    127,
                    127,
                );
            })
            .join()
            .unwrap();
            unsafe {
                assert_eq!(
                    (*job).settings.distribution_pax,
                    DistributionType::DT_ASYMMETRIC
                );
                assert_eq!(settings.distribution_pax, DistributionType::DT_MANUAL);
                assert_eq!((*job).completed.load(Ordering::Acquire), !abort);
                assert_eq!((*job).nodes.len(), if abort { 0 } else { 2 });
                if !abort {
                    assert_eq!((*job).edge_flows.as_slice(), [10]);
                    for node in &(*job).nodes {
                        let flow = (*node.flows).find(StationID::from_base(12)).unwrap();
                        assert_eq!(
                            flow.get_shares().first_key_value(),
                            Some((&10, &StationID::from_base(24)))
                        );
                    }
                }
                drop(Box::from_raw(job));
            }
        }
    }

    /// The job's snapshot is a private copy of the live graph: it keeps the high bit of a
    /// supply and the full 64-bit travel time sum, holds its own edge storage, has no graph shell
    /// and the index of the graph it copied, and does not see a later live mutation, which
    /// survives the job's destruction.
    #[test]
    #[expect(unsafe_code, reason = "builds and releases a job record")]
    fn snapshot_is_an_independent_copy_of_the_live_graph() {
        let mut graph = LinkGraph::new_empty();
        graph.index = LinkGraphID::from_base(42);
        graph.init(1);
        graph.nodes[0].supply = 0xFEDC_BA98;
        graph.nodes[0].demand = 17;
        graph.nodes[0].station = crate::station_type::StationID::from_base(42);
        graph.nodes[0].xy = crate::tile_type::TileIndex::from_base(1234);
        graph.nodes[0].last_update = EconomyDate::from_base(-1);
        let mut edge = super::super::live::BaseEdge::new(NodeID::from_base(0));
        edge.capacity = 65536;
        edge.travel_time_sum = 0xFEDC_BA98_7654_3210;
        graph.nodes[0].edges.push(edge);
        graph.shell = std::ptr::without_provenance_mut(1);
        let settings = LinkGraphSettings {
            recalc_time: 60,
            recalc_interval: 4,
            distribution_pax: crate::linkgraph_type::DistributionType::DT_MANUAL,
            distribution_mail: crate::linkgraph_type::DistributionType::DT_MANUAL,
            distribution_armoured: crate::linkgraph_type::DistributionType::DT_MANUAL,
            distribution_default: crate::linkgraph_type::DistributionType::DT_MANUAL,
            accuracy: 2,
            demand_size: 100,
            demand_distance: 100,
            short_path_saturation: 80,
        };
        let job = Box::into_raw(Box::new(LinkGraphJob::new(
            LinkGraphJobID::from_base(0),
            &graph,
            settings,
        )));
        // SAFETY: The fresh job record and its snapshot, which nothing else borrows.
        unsafe {
            let snapshot = &*(*job).graph;
            assert_ne!(std::ptr::from_ref(snapshot), &raw const graph);
            assert!(snapshot.shell.is_null());
            assert_eq!(snapshot.index, LinkGraphID::from_base(42));
            assert_eq!(
                LinkGraphJob::link_graph_index(job),
                LinkGraphID::from_base(42)
            );
            assert_eq!(snapshot.nodes[0].station.base(), 42);
            assert_eq!(snapshot.nodes[0].supply, 0xFEDC_BA98);
            assert_eq!(
                snapshot.nodes[0].edges[0].travel_time_sum,
                0xFEDC_BA98_7654_3210
            );
            assert_ne!(
                snapshot.nodes[0].edges.as_mut_ptr(),
                graph.nodes[0].edges.as_mut_ptr()
            );
        }
        graph.nodes[0].update_supply(1);
        // SAFETY: As above; the job is released once, here.
        unsafe {
            assert_eq!((&(*(*job).graph).nodes)[0].supply, 0xFEDC_BA98);
            drop(Box::from_raw(job));
        }
        assert_eq!(graph.nodes[0].supply, 0xFEDC_BA99);
        assert_eq!(graph.nodes[0].station.base(), 42);
    }
    /// `_link_graph_job_pool.CleanPool()` joins a job that still runs before it frees it, an
    /// aborted one too, and frees it without publication: a publication would take the abort
    /// assertion, and no station table is bound here to publish to.
    #[test]
    #[expect(unsafe_code, reason = "stores the pooled job's worker and flows")]
    fn cleaning_the_pool_joins_a_running_aborted_job_and_publishes_nothing() {
        static FINISHED: AtomicBool = AtomicBool::new(false);
        let settings = LinkGraphSettings {
            recalc_time: 60,
            recalc_interval: 4,
            distribution_pax: DistributionType::DT_MANUAL,
            distribution_mail: DistributionType::DT_MANUAL,
            distribution_armoured: DistributionType::DT_MANUAL,
            distribution_default: DistributionType::DT_MANUAL,
            accuracy: 2,
            demand_size: 100,
            demand_distance: 100,
            short_path_saturation: 80,
        };
        assert!(JOB_POOL.can_allocate(2));
        // A job without a worker goes with the others.
        for _ in 0..2 {
            JOB_POOL.allocate(|index| LinkGraphJob::new_empty(index, settings));
        }
        let job = JOB_POOL.get(LinkGraphJobID::from_base(1));
        let (release, released) = std::sync::mpsc::channel::<()>();
        let address = job as usize;
        let worker = crate::thread::start_new_thread("ottd:linkgraph", move || {
            released.recv().expect("the test releases the worker");
            // Time for a clean that does not wait to free the job.
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert!(LinkGraphJob::is_job_aborted(address as *const LinkGraphJob));
            // SAFETY: The job lives until this worker is joined.
            unsafe {
                (&raw mut (*(address as *mut LinkGraphJob)).nodes).write(vec![JobNode {
                    flows: Box::into_raw(Box::default()),
                }]);
            }
            FINISHED.store(true, Ordering::Release);
        });
        LinkGraphJob::set_thread(job, worker.expect("a thread starts"));
        LinkGraphJob::abort_job(job);
        release.send(()).expect("the worker waits");
        clean_pool();
        assert!(FINISHED.load(Ordering::Acquire));
        assert_eq!(JOB_POOL.num_items(), 0);
        assert_eq!(JOB_POOL.pool_size(), 0);
        assert_eq!(crate::services_assert::failure_count(), 0);
    }

    /// Asymmetric passenger and mail jobs with `demand_distance == 0` skip distance scaling
    /// (`DemandCalculator` ignores station coordinates), whereas `demand_distance == 255`
    /// scales around `base_distance` and shifts flow toward whichever station is closer.
    #[test]
    #[expect(unsafe_code, reason = "builds and runs a job record")]
    fn asymmetric_demand_with_zero_demand_distance_skips_distance_scaling() {
        let run_case = |class: CargoClass, demand_distance: u8, xy1: u32, xy2: u32| -> (u32, u32) {
            let mut graph = LinkGraph::new_empty();
            let settings = LinkGraphSettings {
                recalc_time: 60,
                recalc_interval: 4,
                distribution_pax: DistributionType::DT_ASYMMETRIC,
                distribution_mail: DistributionType::DT_ASYMMETRIC,
                distribution_armoured: DistributionType::DT_MANUAL,
                distribution_default: DistributionType::DT_MANUAL,
                accuracy: 64,
                demand_size: 0,
                demand_distance,
                short_path_saturation: 250,
            };
            graph.cargo = crate::cargo_type::CargoType::from_base(0);
            graph.init(3);
            graph.nodes[0].supply = 100;
            graph.nodes[0].station = StationID::from_base(1);
            graph.nodes[0].xy = TileIndex::from_base(0);
            graph.nodes[1].demand = 10;
            graph.nodes[1].station = StationID::from_base(2);
            graph.nodes[1].xy = TileIndex::from_base(xy1);
            graph.nodes[2].demand = 10;
            graph.nodes[2].station = StationID::from_base(3);
            graph.nodes[2].xy = TileIndex::from_base(xy2);
            for to in [1_u16, 2] {
                graph.nodes[0].add_edge(
                    NodeID::from_base(to),
                    200,
                    0,
                    0,
                    EdgeUpdateModes::from_element(EdgeUpdateMode::Unrestricted),
                );
            }
            let job = Box::into_raw(Box::new(LinkGraphJob::new(
                LinkGraphJobID::from_base(0),
                &graph,
                settings,
            )));
            // SAFETY: The uniquely owned job record lives until reclaimed below.
            unsafe {
                run(job, CargoClasses::from_element(class), 127, 127);
                let job = Box::from_raw(job);
                (job.edge_flows[0], job.edge_flows[1])
            }
        };

        for class in [CargoClass::Passengers, CargoClass::Mail] {
            let zero_near_first = run_case(class, 0, 3, 100);
            let zero_far_first = run_case(class, 0, 100, 3);
            assert_eq!(
                zero_near_first, zero_far_first,
                "{class:?} demand_distance=0 must be independent of station distance"
            );
            let scaled_near_first = run_case(class, 255, 3, 100);
            let scaled_far_first = run_case(class, 255, 100, 3);
            assert!(
                scaled_near_first.0 > scaled_near_first.1
                    && scaled_far_first.1 > scaled_far_first.0,
                "{class:?} demand_distance=255 must shift flow to the nearer station: {scaled_near_first:?} vs {scaled_far_first:?}"
            );
        }
    }
}
