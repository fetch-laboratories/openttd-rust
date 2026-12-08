/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object_ffi.h The object table and the object bodies' exports. */
#ifndef RUST_OBJECT_FFI_H
#define RUST_OBJECT_FFI_H
#include <cstddef>
#include <cstdint>
struct OpenTTDObjectHiddenArea { size_t index; uint32_t first_tile; };
#include "services_ffi.h"
#include "object_resolver_ffi.h"
#include "command_services_ffi.h"
#include "company_ffi.h"
#include "town_ffi.h"
#include "cargo_storage_ffi.h"
struct OpenTTDGroundCall;
struct OpenTTDTownAuthorityServices;
struct OpenTTDWaterRestorationServices;
struct ObjectSpec;
struct Object;
struct Town;
struct GRFFile;
struct OrthogonalTileArea;
enum class WaterClass : uint8_t;
enum class ObjectAnimationTrigger : uint8_t;
struct OpenTTDObjectGenerationFrame;
struct OpenTTDCmdBuildObject;
struct OpenTTDCmdBuildObjectArea;
struct OpenTTDBuildObjectCosts;
struct OpenTTDBuildObjectAreaCosts;
/** Each member leaf returns the address of the member it names. */
struct OpenTTDObjectServices {
	const uint16_t *(*animation_triggers)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(animation_triggers);
	const OpenTTDTownAuthorityServices *authority;
	const uint8_t *(*build_cost_multiplier)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(build_cost_multiplier);
	int32_t *(*build_date)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(build_date);
	const uint8_t *(*callback_mask)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(callback_mask);
	bool (*can_allocate_item)() noexcept OPENTTD_SERVICE_DEFAULT(can_allocate_item);
	const OpenTTDCargoStorageServices *cargo;
	const uint8_t *(*clear_cost_multiplier)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(clear_cost_multiplier);
	const uint8_t *(*climate)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(climate);
	uint8_t *(*colour)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(colour);
	const OpenTTDCommandServices *command;
	const OpenTTDCompanyServices *company;
	const OpenTTDCommandCostServices *cost;
	void (*delete_object)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(delete_object);
	const int32_t *(*end_of_life_date)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(end_of_life_date);
	const uint16_t *(*flags)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(flags);
	const uint8_t *(*generate_amount)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(generate_amount);
	Object *(*get_by_tile)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_by_tile);
	uint8_t (*get_company_recolour_offset)(const Company *, bool) noexcept OPENTTD_SERVICE_DEFAULT(get_company_recolour_offset);
	uint32_t (*get_object_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_object_index);
	uint8_t (*get_object_random_bits)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_object_random_bits);
	uint16_t (*get_object_type)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_object_type);
	const uint8_t *(*height)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(height);
	const uint32_t *(*index)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	const int32_t *(*introduction_date)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(introduction_date);
	OrthogonalTileArea *(*location)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(location);
	void (*make_object)(uint32_t, uint8_t, uint32_t, WaterClass, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_object);
	Object *(*new_object)(uint16_t, Town *, const OrthogonalTileArea *, int32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(new_object);
	OpenTTDCompanyPoolCursor (*next)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(next);
	bool (*progress_increase)(OpenTTDObjectGenerationFrame *) noexcept OPENTTD_SERVICE_DEFAULT(progress_increase);
	bool (*progress_set)(OpenTTDObjectGenerationFrame *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(progress_set);
	const OpenTTDObjectResolverServices *resolver;
	const OpenTTDWaterRestorationServices *restoration;
	uint32_t (*scale_cargo)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(scale_cargo);
	const OpenTTDSharedServices *shared;
	const uint8_t *(*size)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(size);
	void (*slope_error)(OpenTTDCommandCost *, uint16_t, const int32_t *, const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(slope_error);
	const ObjectSpec *(*spec_get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(spec_get);
	const ObjectSpec *(*spec_get_by_tile)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(spec_get_by_tile);
	size_t (*specs_count)() noexcept OPENTTD_SERVICE_DEFAULT(specs_count);
	Town **(*town)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(town);
	const OpenTTDTownLeaves *towns;
	uint16_t *(*type)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(type);
	uint8_t *(*view)(Object *) noexcept OPENTTD_SERVICE_DEFAULT(view);
	const uint8_t *(*views)(const ObjectSpec *) noexcept OPENTTD_SERVICE_DEFAULT(views);
};
/* All calls are serialized by the game-state mutex, including across the GUI and
 * game threads. Indices survive append. No element pointer or allocation escapes;
 * callbacks may reenter only after every Rust state borrow has ended. */
extern "C" {
uint8_t openttd_rust_object_trigger_tile_abi(const OpenTTDObjectServices *, Object *, uint32_t, ObjectAnimationTrigger, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_trigger_tile(const OpenTTDObjectServices *a0, Object *a1, uint32_t a2, ObjectAnimationTrigger a3, const ObjectSpec *a4) { return openttd_rust_object_trigger_tile_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_object_trigger_abi(const OpenTTDObjectServices *, Object *, ObjectAnimationTrigger, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_trigger(const OpenTTDObjectServices *a0, Object *a1, ObjectAnimationTrigger a2, const ObjectSpec *a3) { return openttd_rust_object_trigger_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_object_counts_reset();
void openttd_rust_object_count_increment(uint16_t);
void openttd_rust_object_count_decrement(uint16_t);
uint16_t openttd_rust_object_count(uint16_t);
uint8_t openttd_rust_object_indirectly_cleared_abi(uint32_t, uint32_t);
extern "C++" inline bool openttd_rust_object_indirectly_cleared(uint32_t a0, uint32_t a1) { return openttd_rust_object_indirectly_cleared_abi(a0, a1) != 0; }
OpenTTDObjectHiddenArea openttd_rust_object_tunnel_hide(uint32_t, uint32_t);
void openttd_rust_object_restore_first(OpenTTDObjectHiddenArea);
void openttd_rust_object_build(const OpenTTDObjectServices *services, uint16_t type, uint32_t tile, uint8_t owner, Town *town, uint8_t view);
void openttd_rust_object_update_hq(const OpenTTDObjectServices *services, uint32_t tile, uint32_t score);
void openttd_rust_object_colours(const OpenTTDObjectServices *services, const Company *c, uint8_t index);
void openttd_rust_object_build_command(const OpenTTDObjectServices *services, const OpenTTDBuildObjectCosts *costs, uint16_t flags, const OpenTTDCmdBuildObject *args);
void openttd_rust_object_build_area(const OpenTTDObjectServices *services, const OpenTTDBuildObjectAreaCosts *costs, uint16_t flags, const OpenTTDCmdBuildObjectArea *args);
void openttd_rust_object_accepted_cargo(const OpenTTDObjectServices *services, uint32_t tile, uint32_t *acceptance, uint64_t *always_accepted);
void openttd_rust_object_produced_cargo(const OpenTTDObjectServices *services, uint32_t tile, uint32_t *produced);
void openttd_rust_object_tile_loop(const OpenTTDObjectServices *services, OpenTTDGroundCall *call, uint32_t tile);
uint8_t openttd_test_object_generate(const OpenTTDObjectServices *services, OpenTTDCommandCost *out, OpenTTDCommandCost *tmp, OpenTTDCommandCost *aux, OpenTTDObjectGenerationFrame *frame);
void openttd_rust_object_terraform(const OpenTTDObjectServices *services, OpenTTDCommandCost *out, uint32_t tile, uint16_t flags, int32_t z_new, Slope tileh_new);
void openttd_rust_object_build_above(const OpenTTDObjectServices *services, OpenTTDCommandCost *out, uint32_t tile, uint16_t flags, int32_t height);
}
#endif /* RUST_OBJECT_FFI_H */
