#pragma once
#include "rust/cargo_registry_ffi.h"
#include "rust/linkgraph_schedule_table.h"
#include "rust/shared_services_table.h"

extern "C" void openttd_test_cargo_services_install(const OpenTTDCargoRegistryServices *);

static void LinkGraphJob()
{
	/* The job reads its cargo's classes through the cargo table. */
	static const int cargo_spec = 0;
	static const OpenTTDCargoRegistryServices cargo{
		.common = nullptr,
		.shared = nullptr,
		.spec = [](uint8_t cargo) noexcept { CHECK(cargo == 0); return const_cast<CargoSpec *>(reinterpret_cast<const CargoSpec *>(&cargo_spec)); },
		.classes = [](const CargoSpec *cs) noexcept -> uint16_t { CHECK(cs == reinterpret_cast<const CargoSpec *>(&cargo_spec)); return 1; },
	};
	openttd_test_cargo_services_install(&cargo);
	static const OpenTTDSharedServices shared{
		.clear_square_services = {},
		.context = nullptr,
		.map_max_x = []() noexcept -> uint32_t { return 127; },
		.map_max_y = []() noexcept -> uint32_t { return 127; },
		.snow_line_support = {},
	};
	static const OpenTTDScheduleServices services{
		.graphs = nullptr,
		.job_pool = nullptr,
		.shared = &shared,
	};
	auto *graph = openttd_rust_live_graph_new(0);
	graph->last_compression = 0;
	openttd_rust_live_graph_init(graph, 2);
	graph->nodes[0].supply = 10; graph->nodes[0].station = 12; graph->nodes[0].xy = 129;
	graph->nodes[1].demand = 1; graph->nodes[1].station = 24; graph->nodes[1].xy = 132;
	auto *edge = openttd_rust_live_node_append_edge(graph, 0);
	edge->capacity = 20; edge->dest_node = 1;
	OpenTTDLinkGraphJobSettings settings{60, 4, 1, 1, 1, 1, 2, 100, 100, 80};
	auto *job = openttd_rust_linkgraph_job_new(graph, 42, &settings);
	job->join_date = 59;
	openttd_rust_schedule_run(&services, job);
	CHECK(job->completed.load(std::memory_order_acquire) && job->nodes.size() == 2);
	for (const auto &node : job->nodes) {
		auto origin = openttd_rust_flow_map_find(node.flows, 12);
		CHECK(origin.found != 0);
		auto share = openttd_rust_flow_shares_begin(origin.flow);
		CHECK(share.found != 0 && share.station == 24 && share.cumulative == 10);
		CHECK(openttd_rust_flow_get_unrestricted(origin.flow) == 10);
	}
	CHECK(job->edge_flows[0] == 10);
	openttd_rust_linkgraph_job_delete(job);
	job = openttd_rust_linkgraph_job_new(graph, 42, &settings);
	job->aborted.store(true, std::memory_order_release);
	openttd_rust_schedule_run(&services, job);
	CHECK(!job->completed.load(std::memory_order_acquire) && job->nodes.empty());
	openttd_rust_linkgraph_job_delete(job);
	openttd_rust_live_graph_delete(graph);
	std::printf("linkgraph private job snapshot/results and pre-start cancellation passed\n");
}
ABI_PROBE(LinkGraphJob);
