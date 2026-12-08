/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file signs_ffi.h Sign command owner boundary; records and names stay in the native pool. */
#ifndef RUST_SIGNS_FFI_H
#define RUST_SIGNS_FFI_H
#include "service_defaults.hpp"
#include "byte_span_ffi.h"
#include "command_cost_ffi.h"
#include "abi-record-company.h"
struct OpenTTDSharedServices;
struct Sign;
/** Signs stay in the native pool. Each member leaf returns the address of a live sign's
 * member; no address survives `delete_sign`. Commands hold the game-state mutex. */
struct OpenTTDSignServices {
	const OpenTTDCommandCostServices *costs;
	const OpenTTDSharedServices *shared;
	bool (*can_allocate)() noexcept OPENTTD_SERVICE_DEFAULT(can_allocate);
	void (*delete_sign)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(delete_sign);
	void (*kdtree_remove)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(kdtree_remove);
	bool *(*kdtree_valid)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(kdtree_valid);
	void (*mark_dirty)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(mark_dirty);
	OpenTTDCompanyPoolCursor (*new_sign)(uint8_t, int32_t, int32_t, int32_t, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(new_sign);
	const uint8_t *(*owner)(const Sign *) noexcept OPENTTD_SERVICE_DEFAULT(owner);
	void (*set_name)(Sign *, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(set_name);
	Sign *(*sign)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(sign);
	void (*update_virt_coord)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(update_virt_coord);
	int32_t *(*x)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(x);
	int32_t *(*y)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(y);
	int32_t *(*z)(Sign *) noexcept OPENTTD_SERVICE_DEFAULT(z);
};
const OpenTTDSignServices &GetRustSignServices() noexcept;
extern "C" {
uint16_t openttd_rust_sign_place(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint32_t, OpenTTDByteSpan);
void openttd_rust_sign_rename(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint16_t, OpenTTDByteSpan);
void openttd_rust_sign_move(const OpenTTDSignServices *, OpenTTDCommandCost *, uint16_t, uint16_t, uint32_t);
uint8_t openttd_rust_company_can_edit_sign_abi(const OpenTTDSignServices *, const Sign *);
extern "C++" inline bool openttd_rust_company_can_edit_sign(const OpenTTDSignServices *a0, const Sign *a1) { return openttd_rust_company_can_edit_sign_abi(a0, a1) != 0; }
}
#endif /* RUST_SIGNS_FFI_H */
