/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_identity_ffi.h Company identity owner and typed native operations. */
#ifndef RUST_COMPANY_IDENTITY_FFI_H
#define RUST_COMPANY_IDENTITY_FFI_H
#include "services_ffi.h"
#include "company_face_ffi.h"
#include "fleet_ffi.h"
#include "engine_ffi.h"
#include "../livery.h"
struct Company;
struct EngineRenew;
struct OpenTTDCommandCost;
struct OpenTTDCommandServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDObjectServices;
struct OpenTTDTownAuthorityServices;
struct OpenTTDCompanyRecord;
struct RustPoolDescriptor;
struct OpenTTDCompanyIdentityServices {
	const OpenTTDTownAuthorityServices *authority;
	const OpenTTDEngineCapabilitiesServices *capabilities;
	const OpenTTDCommandServices *commands;
	const OpenTTDFaceServices *faces;
	const OpenTTDFleetGroupServices *groups;
	Randomizer *randomizer;
	const OpenTTDSharedServices *shared;
	void (OPENTTD_RUST_CALL *admin_update)(const Company *c) noexcept OPENTTD_SERVICE_DEFAULT(admin_update);
	void (OPENTTD_RUST_CALL *build_owner_legend)() noexcept OPENTTD_SERVICE_DEFAULT(build_owner_legend);
	CompanyManagerFace * (OPENTTD_RUST_CALL *face)(Company *c) noexcept OPENTTD_SERVICE_DEFAULT(face);
	bool (OPENTTD_RUST_CALL *is_freight)(uint8_t cargo_type) noexcept OPENTTD_SERVICE_DEFAULT(is_freight);
	const OpenTTDObjectServices * (OPENTTD_RUST_CALL *objects)() noexcept OPENTTD_SERVICE_DEFAULT(objects);
	const RustPoolDescriptor *const *pool; ///< `&_company_pool.descriptor`.
	void (OPENTTD_RUST_CALL *reset_colourmap)() noexcept OPENTTD_SERVICE_DEFAULT(reset_colourmap);
};
const OpenTTDCompanyIdentityServices &GetRustCompanyIdentityServices() noexcept;
extern "C" {
uint8_t *OPENTTD_RUST_CALL openttd_rust_company_colours();
void OPENTTD_RUST_CALL openttd_rust_company_reset_livery(const OpenTTDCompanyIdentityServices *, OpenTTDCompanyRecord *);
void OPENTTD_RUST_CALL openttd_rust_company_update_liveries(const OpenTTDCompanyIdentityServices *, OpenTTDCompanyRecord *);
void OPENTTD_RUST_CALL openttd_rust_company_manager_face(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_company_colour(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, LiveryScheme, bool, Colours);
void OPENTTD_RUST_CALL openttd_rust_company_rename(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan);
void OPENTTD_RUST_CALL openttd_rust_president_rename(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan);
LiveryScheme OPENTTD_RUST_CALL openttd_rust_engine_livery_scheme(const OpenTTDCompanyIdentityServices *, uint16_t, uint16_t, OpenTTDVehicle *);
}
#endif
