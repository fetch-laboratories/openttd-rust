/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_identity_ffi.h Company identity owner and typed native operations. */
#ifndef RUST_COMPANY_IDENTITY_FFI_H
#define RUST_COMPANY_IDENTITY_FFI_H
#include "services_ffi.h"
#include "fleet_ffi.h"
#include "engine_ffi.h"
#include "../livery.h"
struct Company;
struct OpenTTDCommandCost;
struct OpenTTDCommandServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDObjectServices;
struct OpenTTDCompanyRecord;
struct RustPoolDescriptor;
#include "abi-table-company_identity.h"
const OpenTTDCompanyIdentityServices &GetRustCompanyIdentityServices() noexcept;
extern "C" {
uint8_t *OPENTTD_RUST_CALL openttd_rust_company_colours();
const Livery *OPENTTD_RUST_CALL openttd_rust_engine_livery(const OpenTTDCompanyIdentityServices *, uint16_t, uint8_t, uint16_t, OpenTTDVehicle *, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_company_reset_livery(OpenTTDCompanyRecord *);
void OPENTTD_RUST_CALL openttd_rust_company_manager_face(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_company_colour(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, LiveryScheme, bool, Colours);
void OPENTTD_RUST_CALL openttd_rust_company_rename(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan);
void OPENTTD_RUST_CALL openttd_rust_president_rename(const OpenTTDCompanyIdentityServices *, OpenTTDCommandCost *, uint16_t, OpenTTDByteSpan);
LiveryScheme OPENTTD_RUST_CALL openttd_rust_engine_livery_scheme(const OpenTTDCompanyIdentityServices *, uint16_t, uint16_t, OpenTTDVehicle *);
}
#endif
