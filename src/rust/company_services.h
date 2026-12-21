/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file company_services.h Shared current-company context for synchronous Rust callbacks. */
#ifndef RUST_COMPANY_SERVICES_H
#define RUST_COMPANY_SERVICES_H
#include "../company_type.h"
#include "../company_func.h"
#include "../company_base.h"
#include "company_ffi.h"
#include "../company_gui.h"
#include "../vehicle_base.h"

inline UnitID RustCompanyUseVehicleUnit(CompanyID owner, VehicleType type, UnitID unit) noexcept { return Company::Get(owner)->freeunits[type].UseID(unit); }
inline void *RustCompanyGroupAll(Company *company, uint8_t type) noexcept { return company->group_all[static_cast<VehicleType>(type)].state.state; }
inline void *RustCompanyGroupDefault(Company *company, uint8_t type) noexcept { return company->group_default[static_cast<VehicleType>(type)].state.state; }
inline void RustCompanyReleaseFreeGroup(Company *company, uint16_t number) noexcept { company->freegroups.ReleaseID(number); }
inline bool RustCompanyAllowsPublicKey(uint8_t company, std::string_view public_key) noexcept { return Company::Get(company)->allow_list.Contains(public_key); }
inline CompanyID OpenTTDCurrentCompany() noexcept { return _current_company; }
inline void OpenTTDSetCurrentCompany(CompanyID company) noexcept { _current_company = company; }
inline uint8_t RustCurrentCompanyID() noexcept { return OpenTTDCurrentCompany().base(); }
inline void RustSetCurrentCompanyID(uint8_t company) noexcept { OpenTTDSetCurrentCompany(CompanyID(company)); }
inline void RustInfrastructureDirty(uint8_t owner) noexcept { DirtyCompanyInfrastructureWindows(CompanyID(owner)); }
inline bool RustIsLocalCompany() noexcept { return IsLocalCompany(); }
inline uint8_t RustLocalCompanyID() noexcept { return _local_company.base(); }
/** Shared pool traversal preserves the native ascending ID order. */
inline Company *RustCompanyNext(uint32_t from) noexcept
{
	for (Company *c : Company::Iterate(from)) return c;
	return nullptr;
}
inline uint32_t RustNextCompanyID(uint32_t from) noexcept
{
	Company *c = RustCompanyNext(from);
	return c == nullptr ? UINT32_MAX : c->index.base();
}
#endif /* RUST_COMPANY_SERVICES_H */
