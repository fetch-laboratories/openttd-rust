/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `linkgraph_sl.cpp`: code handling saving and loading of link graphs. Holds the `LGRP`,
//! `LGRJ` and `LGRS` chunks, the struct lists of a graph's nodes and edges, the proxy that
//! saves a job's graph snapshot through the graph's description, and `AfterLoadLinkGraphs`.
//!
//! Each handler reaches the graph and job pools and the schedule's queues through the schedule
//! table the codec's services name. A record, a node or an edge is read and written only
//! between codec calls or through the addresses the tables hand the codec; no borrow of one
//! spans a codec call, and nothing a codec call reaches grows the vector that holds it.
//! `_num_nodes`, `_linkgraph` and `_linkgraph_from` are process-wide statics, as in the
//! original, which the codec's serialized thread alone reaches.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, View, slc_null, slc_var, sle_condvar,
    sle_condvar_proc, sle_reflist, sle_var, sleg_struct, sleg_structlist,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, set_array_index, set_struct_list_length, version_before,
};
use crate::game_state::GameState;
use crate::linkgraph::job::LinkGraphJob;
use crate::linkgraph::live::{BaseEdge, BaseNode, LinkGraph};
use crate::linkgraph_schedule::{self, Services, State};
use crate::linkgraph_type::{LinkGraphID, LinkGraphJobID, NodeID};
use crate::pool::PoolId;
use crate::station_type::StationID;
use crate::witness;
use std::ffi::c_void;
use std::mem::offset_of;

/// The schedule table the codec's services name.
#[expect(unsafe_code, reason = "reads the process-lifetime schedule table")]
pub(super) fn schedule(services: &OpenTTDSaveLoadServices) -> &'static Services {
    // SAFETY: Native code installs the process-lifetime schedule table in the codec's
    // services before any save or load.
    unsafe { &*services.schedule }
}

/// `_num_nodes`.
static NUM_NODES: GameState<u16> = GameState::new(0);
/// `_linkgraph`: contains the current linkgraph being saved/loaded.
static LINKGRAPH: GameState<*mut LinkGraph> = GameState::new(std::ptr::null_mut());
/// `_linkgraph_from`: contains the current "from" node being saved/loaded.
static LINKGRAPH_FROM: GameState<NodeID> = GameState::new(NodeID::INVALID_NODE);

/// The address of `_num_nodes`, whatever the object.
extern "C" fn num_nodes_address(_base: *mut c_void, _extra: usize) -> *mut c_void {
    NUM_NODES.get().cast()
}

/// `_linkgraph` and `_linkgraph_from`.
#[expect(unsafe_code, reason = "reads the codec's process-wide statics")]
fn current() -> (*mut LinkGraph, NodeID) {
    // SAFETY: The module's contract: the codec's serialized thread.
    unsafe { (*LINKGRAPH.get(), *LINKGRAPH_FROM.get()) }
}

/// `_linkgraph = lg`.
#[expect(unsafe_code, reason = "writes the codec's process-wide static")]
fn set_linkgraph(lg: *mut LinkGraph) {
    // SAFETY: The module's contract: the codec's serialized thread.
    unsafe { *LINKGRAPH.get() = lg };
}

/// `_linkgraph_from = from`.
#[expect(unsafe_code, reason = "writes the codec's process-wide static")]
fn set_linkgraph_from(from: NodeID) {
    // SAFETY: The module's contract: the codec's serialized thread.
    unsafe { *LINKGRAPH_FROM.get() = from };
}

/// `SlLinkgraphEdge`: the `edges` struct list of a node.
pub(crate) struct SlLinkgraphEdge {
    load_description: LoadDescription,
}
static SL_LINKGRAPH_EDGE: SlLinkgraphEdge = SlLinkgraphEdge {
    load_description: LoadDescription::new(),
};

/// `SlLinkgraphEdge::description`.
static SL_LINKGRAPH_EDGE_DESC: [SaveLoad; 7] = [
    sle_var(
        b"capacity",
        offset_of!(BaseEdge, capacity),
        VarTypes::SLE_UINT32,
    ),
    sle_var(b"usage", offset_of!(BaseEdge, usage), VarTypes::SLE_UINT32),
    sle_condvar(
        b"travel_time_sum",
        offset_of!(BaseEdge, travel_time_sum),
        VarTypes::SLE_UINT64,
        SaveLoadVersion::SLV_LINKGRAPH_TRAVEL_TIME,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"last_unrestricted_update",
        offset_of!(BaseEdge, last_unrestricted_update),
        VarTypes::SLE_INT32,
    ),
    sle_condvar(
        b"last_restricted_update",
        offset_of!(BaseEdge, last_restricted_update),
        VarTypes::SLE_INT32,
        SaveLoadVersion::SLV_187,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"dest_node",
        offset_of!(BaseEdge, dest_node),
        VarTypes::SLE_UINT16,
    ),
    sle_condvar(
        b"next_edge",
        offset_of!(BaseEdge, dest_node),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_LINKGRAPH_EDGES,
    ),
];

/// `_linkgraph_edge_sl_compat`: original field order for `SlLinkgraphEdge`.
static LINKGRAPH_EDGE_SL_COMPAT: [SaveLoadCompat; 6] = [
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_191),
    slc_var(b"capacity"),
    slc_var(b"usage"),
    slc_var(b"last_unrestricted_update"),
    slc_var(b"last_restricted_update"),
    slc_var(b"next_edge"),
];

impl StructHandler for SlLinkgraphEdge {
    #[expect(unsafe_code, reason = "walks the saved node's edges in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let bn = object.cast::<BaseNode>();
        // SAFETY: The module's contract: the node being saved, whose edges nothing changes
        // while it is saved; the reads end before each codec call.
        let (edges, length) = unsafe { ((*bn).edges.as_mut_ptr(), (*bn).edges.len()) };
        set_struct_list_length(services, length);
        for i in 0..length {
            sl_object(services, edges.wrapping_add(i).cast(), self.description())?;
        }
        Ok(())
    }

    #[expect(
        unsafe_code,
        reason = "appends to the loaded node's edges and reads the graph being loaded"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let bn = object.cast::<BaseNode>();
        let (linkgraph, from) = current();
        if version_before(SaveLoadVersion::SLV_LINKGRAPH_EDGES) {
            // SAFETY: The module's contract: the graph being loaded, one field-sized read.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the original's uint16_t max_size of the graph's Size()"
            )]
            let max_size = unsafe { (*linkgraph).nodes.len() } as u16;
            let mut edges = vec![BaseEdge::new(NodeID::INVALID_NODE); usize::from(max_size)];

            if version_before(SaveLoadVersion::SLV_191) {
                /* We used to save the full matrix ... */
                for to in 0..max_size {
                    let edge = &raw mut edges[usize::from(to)];
                    sl_object(services, edge.cast(), self.load_description.get())?;
                }
            } else {
                let mut used_size = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
                    usize::from(max_size)
                } else {
                    get_struct_list_length(services, usize::from(u16::MAX))?
                };

                /* ... but as that wasted a lot of space we save a sparse matrix now. */
                let mut to = from;
                while to != NodeID::INVALID_NODE {
                    if used_size == 0 {
                        return Err(corrupt("Link graph structure overflow"));
                    }
                    used_size -= 1;

                    if to.base() >= max_size {
                        return Err(corrupt("Link graph structure overflow"));
                    }
                    let edge = &raw mut edges[usize::from(to.base())];
                    sl_object(services, edge.cast(), self.load_description.get())?;
                    to = edges[usize::from(to.base())].dest_node;
                }

                if !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) && used_size > 0 {
                    return Err(corrupt("Corrupted link graph"));
                }
            }

            // SAFETY: The module's contract: the node being loaded, which no codec call
            // reaches while this borrow lasts.
            let node_edges = unsafe { &mut (*bn).edges };
            /* Build edge list from edge matrix. */
            let mut to = edges[usize::from(from.base())].dest_node;
            while to != NodeID::INVALID_NODE {
                let mut edge = edges[usize::from(to.base())];
                edge.dest_node = to;
                node_edges.push(edge);
                to = edges[usize::from(to.base())].dest_node;
            }
            /* Sort by destination. */
            node_edges.sort_unstable_by_key(|edge| edge.dest_node);
        } else {
            /* Edge data is now a simple vector and not any kind of matrix. */
            let size = get_struct_list_length(services, usize::from(u16::MAX))?;
            for _ in 0..size {
                // SAFETY: The module's contract: the node being loaded; the borrow ends
                // before the codec loads the new edge in place.
                let edge = unsafe {
                    let node_edges = &mut (*bn).edges;
                    node_edges.push(BaseEdge::new(NodeID::INVALID_NODE));
                    node_edges.as_mut_ptr().wrapping_add(node_edges.len() - 1)
                };
                sl_object(services, edge.cast(), self.load_description.get())?;
            }
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_LINKGRAPH_EDGE_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &LINKGRAPH_EDGE_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_LINKGRAPH_EDGE.load_description
    }
}

/// `SlLinkgraphNode`: the `nodes` struct list of a graph.
pub(crate) struct SlLinkgraphNode {
    load_description: LoadDescription,
}
static SL_LINKGRAPH_NODE: SlLinkgraphNode = SlLinkgraphNode {
    load_description: LoadDescription::new(),
};

/// `SlLinkgraphNode::description`.
static SL_LINKGRAPH_NODE_DESC: [SaveLoad; 6] = [
    sle_condvar(
        b"xy",
        offset_of!(BaseNode, xy),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_191,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"supply",
        offset_of!(BaseNode, supply),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"demand",
        offset_of!(BaseNode, demand),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"station",
        offset_of!(BaseNode, station),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"last_update",
        offset_of!(BaseNode, last_update),
        VarTypes::SLE_INT32,
    ),
    sleg_structlist(b"edges", &SL_LINKGRAPH_EDGE),
];

/// `_linkgraph_node_sl_compat`: original field order for `SlLinkgraphNode`.
static LINKGRAPH_NODE_SL_COMPAT: [SaveLoadCompat; 6] = [
    slc_var(b"xy"),
    slc_var(b"supply"),
    slc_var(b"demand"),
    slc_var(b"station"),
    slc_var(b"last_update"),
    slc_var(b"edges"),
];

impl StructHandler for SlLinkgraphNode {
    #[expect(unsafe_code, reason = "walks the saved graph's nodes in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let lg = object.cast::<LinkGraph>();
        set_linkgraph(lg);

        // SAFETY: The module's contract: the graph being saved, whose nodes nothing changes
        // while it is saved; the reads end before each codec call.
        let (nodes, size) = unsafe { ((*lg).nodes.as_mut_ptr(), (*lg).size()) };
        set_struct_list_length(services, usize::from(size.base()));
        for from in 0..size.base() {
            set_linkgraph_from(NodeID::from_base(from));
            sl_object(
                services,
                nodes.wrapping_add(usize::from(from)).cast(),
                self.description(),
            )?;
        }
        Ok(())
    }

    #[expect(
        unsafe_code,
        reason = "sizes the loaded graph's nodes and loads them in place"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let lg = object.cast::<LinkGraph>();
        set_linkgraph(lg);

        #[expect(
            clippy::cast_possible_truncation,
            reason = "the original's (uint16_t) of the struct list length"
        )]
        let length = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            // SAFETY: The module's contract: the codec's serialized thread.
            unsafe { *NUM_NODES.get() }
        } else {
            get_struct_list_length(services, usize::from(u16::MAX))? as u16
        };
        // SAFETY: The module's contract: the graph being loaded, which nothing else borrows.
        unsafe { (*lg).init(u32::from(length)) };
        for from in 0..length {
            set_linkgraph_from(NodeID::from_base(from));
            // SAFETY: As above; loading a node's edges leaves the nodes in place.
            let node = unsafe { (*lg).nodes.as_mut_ptr().wrapping_add(usize::from(from)) };
            sl_object(services, node.cast(), self.load_description.get())?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_LINKGRAPH_NODE_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &LINKGRAPH_NODE_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_LINKGRAPH_NODE.load_description
    }
}

/// `GetLinkGraphDesc`: the description of a link graph.
static LINK_GRAPH_DESC: [SaveLoad; 4] = [
    sle_var(
        b"last_compression",
        offset_of!(LinkGraph, last_compression),
        VarTypes::SLE_INT32,
    ),
    sle_condvar_proc(
        b"num_nodes",
        num_nodes_address,
        0,
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH,
    ),
    sle_var(b"cargo", offset_of!(LinkGraph, cargo), VarTypes::SLE_UINT8),
    sleg_structlist(b"nodes", &SL_LINKGRAPH_NODE),
];

/// `_linkgraph_sl_compat`: original field order for `link_graph_desc`.
static LINKGRAPH_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"last_compression"),
    slc_var(b"num_nodes"),
    slc_var(b"cargo"),
    slc_var(b"nodes"),
];

/// `SlLinkgraphJobProxy`: one of the members of a `LinkGraphJob` is a `LinkGraph`, but
/// `SLEG_STRUCT()` doesn't allow us to select a member. So instead, this glue accepts a
/// `LinkGraphJob`, gets the `LinkGraph`, and uses that to call the save/load routines for a
/// regular `LinkGraph`.
pub(crate) struct SlLinkgraphJobProxy {
    load_description: LoadDescription,
}
static SL_LINKGRAPH_JOB_PROXY: SlLinkgraphJobProxy = SlLinkgraphJobProxy {
    load_description: LoadDescription::new(),
};

/// `lgj->Graph()` of the job record `object`.
#[expect(unsafe_code, reason = "reads the job record's snapshot pointer")]
fn job_graph(object: *mut c_void) -> *mut LinkGraph {
    // SAFETY: The module's contract: a live job record, one field-sized read.
    unsafe { (&raw const (*object.cast::<LinkGraphJob>()).graph).read() }
}

impl StructHandler for SlLinkgraphJobProxy {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, job_graph(object).cast(), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(
            services,
            job_graph(object).cast(),
            self.load_description.get(),
        )
    }

    fn description(&self) -> &'static [SaveLoad] {
        &LINK_GRAPH_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &LINKGRAPH_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_LINKGRAPH_JOB_PROXY.load_description
    }
}

/// The address of `link_graph.index`, the index of the job's graph snapshot.
extern "C" fn link_graph_index_address(base: *mut c_void, _extra: usize) -> *mut c_void {
    job_graph(base)
        .wrapping_byte_add(offset_of!(LinkGraph, index))
        .cast()
}

/// `job_desc`: the job's own members, after the settings rows.
static JOB_DESC: [SaveLoad; 3] = [
    sle_var(
        b"join_date",
        offset_of!(LinkGraphJob, join_date),
        VarTypes::SLE_INT32,
    ),
    sle_condvar_proc(
        b"link_graph.index",
        link_graph_index_address,
        0,
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_struct(b"linkgraph", &SL_LINKGRAPH_JOB_PROXY),
];

/// `GetLinkGraphJobDesc`'s `saveloads`, built on the first call and not touched later on.
static JOB_SAVELOADS: GameState<Vec<SaveLoad>> = GameState::new(Vec::new());

/// `GetLinkGraphJobDesc`: the description of a link graph job. The settings struct is derived
/// from the global settings saveload array. The exact entries are calculated when the function
/// is called the first time.
///
/// It's necessary to keep a copy of the settings for each link graph job so that you can
/// change the settings while in-game and still not mess with current link graph runs. Of
/// course the settings have to be saved and loaded, too, to avoid desyncs.
#[expect(
    unsafe_code,
    reason = "builds and reads the codec's process-wide description"
)]
fn link_graph_job_desc(services: &OpenTTDSaveLoadServices) -> &'static [SaveLoad] {
    // SAFETY: The module's contract: the codec's serialized thread; the description is built
    // once, before any borrow of it is handed out, and never changes after.
    let saveloads = unsafe { &mut *JOB_SAVELOADS.get() };

    /* Build the SaveLoad array on first call and don't touch it later on */
    if saveloads.is_empty() {
        /* Each row's extra data is the offset of its member of the LinkGraphSettings. Use it
         * together with the address of the settings struct inside the job to find the final
         * memory address. */
        let settings = schedule(services).linkgraph_settings();
        for member in View::Native(settings).entries(services) {
            saveloads.push(SaveLoad::relocated(
                services,
                member,
                offset_of!(LinkGraphJob, settings),
            ));
        }

        for sld in &JOB_DESC {
            saveloads.push(sld.copy());
        }
    }

    saveloads
}

/// `_linkgraph_job_sl_compat`: original field order for `job_desc`.
static LINKGRAPH_JOB_SL_COMPAT: [SaveLoadCompat; 13] = [
    slc_var(b"linkgraph.recalc_interval"),
    slc_var(b"linkgraph.recalc_time"),
    slc_var(b"linkgraph.distribution_pax"),
    slc_var(b"linkgraph.distribution_mail"),
    slc_var(b"linkgraph.distribution_armoured"),
    slc_var(b"linkgraph.distribution_default"),
    slc_var(b"linkgraph.accuracy"),
    slc_var(b"linkgraph.demand_distance"),
    slc_var(b"linkgraph.demand_size"),
    slc_var(b"linkgraph.short_path_saturation"),
    slc_var(b"join_date"),
    slc_var(b"link_graph.index"),
    slc_var(b"linkgraph"),
];

/// `GetLinkGraphScheduleDesc`: the description of the link graph schedule.
static SCHEDULE_DESC: [SaveLoad; 2] = [
    sle_reflist(
        b"schedule",
        offset_of!(State, schedule),
        SLRefType::REF_LINK_GRAPH,
    ),
    sle_reflist(
        b"running",
        offset_of!(State, running),
        SLRefType::REF_LINK_GRAPH_JOB,
    ),
];

/// `_linkgraph_schedule_sl_compat`: original field order for `schedule_desc`.
static LINKGRAPH_SCHEDULE_SL_COMPAT: [SaveLoadCompat; 2] =
    [slc_var(b"schedule"), slc_var(b"running")];

/// `AfterLoadLinkGraphs`: spawn the threads for running link graph calculations. Has to be
/// done after loading as the cargo classes might have changed.
#[expect(unsafe_code, reason = "walks the live graph and job pools")]
pub(crate) fn after_load_link_graphs(
    s: &Services,
    company: &crate::company::Services,
    stations: &crate::station_service::World,
) {
    if version_before(SaveLoadVersion::SLV_191) {
        // `Station::GetIfValid(id)`, then `UpdateLocation(st->xy)` of the node.
        let update_locations = |lg: *mut LinkGraph| {
            // SAFETY: A live graph or snapshot; each size read ends before the station calls.
            for node_id in 0..unsafe { (*lg).size().base() } {
                // SAFETY: As above.
                let station: StationID = unsafe { (&(*lg).nodes)[usize::from(node_id)].station };
                let st = (stations.get)(station.base());
                if !st.is_null() && (stations.is_station)(st) {
                    let xy = crate::base_station_base::xy(st);
                    // SAFETY: As above; no call lies inside this borrow.
                    unsafe { (&mut (*lg).nodes)[usize::from(node_id)].update_location(xy) };
                }
            }
        };

        // SAFETY: The schedule table's live pools; updating a location calls nothing that
        // allocates or frees a graph or a job.
        for (_, _, lg) in unsafe { s.graphs().pool().iter() } {
            update_locations(lg);
        }

        // SAFETY: As above.
        for (_, _, lgj) in unsafe { s.job_pool().iter() } {
            update_locations(job_graph(lgj.cast()));
        }
    }

    linkgraph_schedule::spawn_all(s);

    if !(company.finance.networking)() || (company.network_server)() {
        linkgraph_schedule::after_load_link_graph_pause_control();
    }
}

/// `AfterLoadLinkGraphs`, for `AfterLoadGame`.
///
/// # Safety
/// The three tables are the process-lifetime native tables.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol over the caller's tables"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_linkgraph_after_load(
    s: *const Services,
    company: *const crate::company::Services,
    stations: *const crate::station_service::World,
) {
    // SAFETY: This function's contract.
    unsafe { after_load_link_graphs(&*s, &*company, &*stations) }
}

/// `LGRPChunkHandler`: all link graphs.
pub(crate) struct Lgrp;
pub(crate) static LGRP: Lgrp = Lgrp;

impl RustChunkHandler for Lgrp {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"LGRP")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "iterates the live link graph pool")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &LINK_GRAPH_DESC)?;

        // SAFETY: The schedule table's live pool; saving allocates and frees no graph, and
        // each step's reads end before the row is written.
        for (index, _, lg) in unsafe { schedule(services).graphs().pool().iter() } {
            // A pool index is below `LinkGraphID::End`.
            set_array_index(index as u32);
            sl_object(services, lg.cast(), &LINK_GRAPH_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`LinkGraphID(index)` narrows the int index to its uint16_t"
    )]
    #[expect(unsafe_code, reason = "reads the live link graph pool")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &LINK_GRAPH_DESC, &LINKGRAPH_SL_COMPAT)?;
        let graphs = schedule(services).graphs();

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let id = LinkGraphID::from_base(index as u16);
            // The errors of `new (LinkGraphID(index)) LinkGraph()`, returned before the
            // allocation so that no Rust frame spans the native throw.
            if id.index() >= LinkGraphID::End.index() {
                return Err(corrupt(format!(
                    "LinkGraph index {} out of range ({})",
                    id.base(),
                    LinkGraphID::End.base()
                )));
            }
            // SAFETY: The table's live pool.
            if unsafe { graphs.pool().is_valid_id(id) } {
                return Err(corrupt(format!(
                    "LinkGraph index {} already in use",
                    id.base()
                )));
            }
            let lg = (graphs.allocate_at)(id.base());
            sl_object(services, lg.cast(), &slt)?;
        }
        Ok(())
    }
}

/// `LGRJChunkHandler`: all link graph jobs.
pub(crate) struct Lgrj;
pub(crate) static LGRJ: Lgrj = Lgrj;

impl RustChunkHandler for Lgrj {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"LGRJ")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "iterates the live link graph job pool")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let desc = link_graph_job_desc(services);
        sl_table_header(services, desc)?;

        // SAFETY: The schedule table's live pool; saving allocates and frees no job, and each
        // step's reads end before the row is written.
        for (index, _, lgj) in unsafe { schedule(services).job_pool().iter() } {
            // A pool index is below `LinkGraphJobID::End`.
            set_array_index(index as u32);
            sl_object(services, lgj.cast(), desc)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`LinkGraphJobID(index)` narrows the int index to its uint16_t"
    )]
    #[expect(unsafe_code, reason = "reads the live link graph job pool")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(
            services,
            link_graph_job_desc(services),
            &LINKGRAPH_JOB_SL_COMPAT,
        )?;
        let s = schedule(services);

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let id = LinkGraphJobID::from_base(index as u16);
            // The errors of `new (LinkGraphJobID(index)) LinkGraphJob()`, returned before the
            // allocation so that no Rust frame spans the native throw.
            if id.index() >= LinkGraphJobID::End.index() {
                return Err(corrupt(format!(
                    "LinkGraphJob index {} out of range ({})",
                    id.base(),
                    LinkGraphJobID::End.base()
                )));
            }
            // SAFETY: The table's live pool.
            if unsafe { s.job_pool().is_valid_id(id) } {
                return Err(corrupt(format!(
                    "LinkGraphJob index {} already in use",
                    id.base()
                )));
            }
            let lgj = s.new_job_at(id);
            sl_object(services, lgj.cast(), &slt)?;
        }
        Ok(())
    }
}

/// `LGRSChunkHandler`: the link graph schedule, whose two queues the codec reads and writes in
/// place, so that a failed load leaves what it read.
pub(crate) struct Lgrs;
pub(crate) static LGRS: Lgrs = Lgrs;

impl RustChunkHandler for Lgrs {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"LGRS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &SCHEDULE_DESC)?;

        set_array_index(0);
        sl_object(
            services,
            linkgraph_schedule::instance().cast(),
            &SCHEDULE_DESC,
        )
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &SCHEDULE_DESC, &LINKGRAPH_SCHEDULE_SL_COMPAT)?;

        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
            return Ok(());
        }
        sl_object(services, linkgraph_schedule::instance().cast(), &slt)?;
        witness::hit(witness::SCHEDULE_IMPORT);
        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
            return Err(corrupt("Too many LGRS entries"));
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_object(
            services,
            linkgraph_schedule::instance().cast(),
            &SCHEDULE_DESC,
        )?;
        witness::hit(witness::SCHEDULE_IMPORT);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
