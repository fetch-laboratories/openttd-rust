/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_definitions_ffi.h Native spec storage and canonical payload operations. */
#ifndef RUST_STATION_DEFINITIONS_FFI_H
#define RUST_STATION_DEFINITIONS_FFI_H
#include "service_defaults.hpp"
#include "../newgrf_commons.h"
struct StationSpec;
struct OpenTTDSharedServices;
struct RoadStopSpec;
struct GRFFile;
struct SpriteGroup;
using OpenTTDStationSequence = std::vector<DrawTileSeqStruct>;
/** Storage for the sequence vector that Rust holds on its stack. */
struct alignas(8) OpenTTDStationSequenceStorage { uint8_t storage[32]; };
struct OpenTTDAction2Services;
struct OpenTTDGrfLoadingServices;
struct OpenTTDStationDefinitionServices {
	const OpenTTDSharedServices *shared;
	void (*station_class)(StationSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_class);
	void (*station_name)(StationSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_name);
	void (*station_class_name)(StationSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_class_name);
	void (*station_cargo_triggers)(StationSpec *spec, CargoTypes value) noexcept OPENTTD_SERVICE_DEFAULT(station_cargo_triggers);
	void (*station_callback_mask)(StationSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_callback_mask);
	void (*station_flags)(StationSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_flags);
	void (*station_set_group)(StationSpec *spec, CargoType cargo, const SpriteGroup *group) noexcept OPENTTD_SERVICE_DEFAULT(station_set_group);
	void (*road_class)(RoadStopSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_class);
	void (*road_name)(RoadStopSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_name);
	void (*road_class_name)(RoadStopSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_class_name);
	void (*road_cargo_triggers)(RoadStopSpec *spec, CargoTypes value) noexcept OPENTTD_SERVICE_DEFAULT(road_cargo_triggers);
	void (*road_callback_mask)(RoadStopSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_callback_mask);
	void (*road_flags)(RoadStopSpec *spec, uint32_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_flags);
	void (*road_set_group)(RoadStopSpec *spec, CargoType cargo, const SpriteGroup *group) noexcept OPENTTD_SERVICE_DEFAULT(road_set_group);
	void (*station_disallowed_platforms)(StationSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_disallowed_platforms);
	void (*station_disallowed_lengths)(StationSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_disallowed_lengths);
	void (*station_cargo_threshold)(StationSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_cargo_threshold);
	void (*road_stop_type)(RoadStopSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_stop_type);
	void (*road_draw_mode)(RoadStopSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_draw_mode);
	void (*road_build_cost)(RoadStopSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_build_cost);
	void (*road_clear_cost)(RoadStopSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_clear_cost);
	void (*station_render_clear)(StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_render_clear);
	void (*station_render_reserve)(StationSpec *spec, uint16_t count) noexcept OPENTTD_SERVICE_DEFAULT(station_render_reserve);
	size_t (*station_render_size)(const StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_render_size);
	NewGRFSpriteLayout * (*station_render_append)(StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_render_append);
	void (*station_render_pop)(StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_render_pop);
	void (*station_render_copy_append)(StationSpec *spec, const StationSpec *source, size_t index) noexcept OPENTTD_SERVICE_DEFAULT(station_render_copy_append);
	OpenTTDStationSequence *(*sequence_construct)(OpenTTDStationSequenceStorage *) noexcept OPENTTD_SERVICE_DEFAULT(sequence_construct);
	void (*sequence_destroy)(OpenTTDStationSequence *) noexcept OPENTTD_SERVICE_DEFAULT(sequence_destroy);
	DrawTileSeqStruct * (*sequence_append)(OpenTTDStationSequence *) noexcept OPENTTD_SERVICE_DEFAULT(sequence_append);
	void (*layout_sequence_move)(NewGRFSpriteLayout *, OpenTTDStationSequence *) noexcept OPENTTD_SERVICE_DEFAULT(layout_sequence_move);
	void (*layout_original)(NewGRFSpriteLayout *layout, uint32_t index) noexcept OPENTTD_SERVICE_DEFAULT(layout_original);
	void (*station_custom_assign)(StationSpec *spec, uint16_t key, const uint8_t *data, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(station_custom_assign);
	void (*station_custom_tile)(StationSpec *spec, uint16_t key, size_t index, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_custom_tile);
	void (*station_custom_copy)(StationSpec *spec, const StationSpec *source) noexcept OPENTTD_SERVICE_DEFAULT(station_custom_copy);
	size_t (*station_tileflags_size)(const StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_tileflags_size);
	void (*station_tileflags_resize)(StationSpec *spec, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(station_tileflags_resize);
	void (*station_pylons)(StationSpec *spec, uint8_t index, bool set) noexcept OPENTTD_SERVICE_DEFAULT(station_pylons);
	void (*station_wires)(StationSpec *spec, uint8_t index, bool set) noexcept OPENTTD_SERVICE_DEFAULT(station_wires);
	void (*station_blocked)(StationSpec *spec, uint8_t index, bool set) noexcept OPENTTD_SERVICE_DEFAULT(station_blocked);
	void (*station_tileflags_assign)(StationSpec *spec, const uint8_t *data, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(station_tileflags_assign);
	size_t (*station_bridge_size)(const StationSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(station_bridge_size);
	void (*station_bridge_resize)(StationSpec *spec, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(station_bridge_resize);
	size_t (*road_bridge_size)(const RoadStopSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(road_bridge_size);
	void (*station_bridge_height)(StationSpec *spec, size_t index, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_bridge_height);
	void (*station_bridge_pillars)(StationSpec *spec, size_t index, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(station_bridge_pillars);
	void (*road_bridge_height)(RoadStopSpec *spec, size_t index, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_bridge_height);
	void (*road_bridge_pillars)(RoadStopSpec *spec, size_t index, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(road_bridge_pillars);
};
const OpenTTDStationDefinitionServices &GetStationDefinitionServices() noexcept;
extern "C" {
void openttd_rust_station_class_set_name(const StationSpec *, StringID);
void openttd_rust_roadstop_class_set_name(const RoadStopSpec *, StringID);
}
#endif
