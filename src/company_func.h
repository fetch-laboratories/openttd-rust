/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file company_func.h Functions related to companies. */

#ifndef COMPANY_FUNC_H
#define COMPANY_FUNC_H

#include "command_type.h"
#include "company_type.h"
#include "gfx_type.h"
#include "vehicle_type.h"
#include "rust/call_ffi.h"
#include "rust/owned_bytes.h"

void ChangeOwnershipOfCompanyItems(Owner old_owner, Owner new_owner);
void SetLocalCompany(CompanyID new_company);
void ShowBuyCompanyDialog(CompanyID company, bool hostile_takeover);
void CompanyAdminUpdate(const Company *company);
void CompanyAdminBankrupt(CompanyID company_id);

Money GetAvailableMoney(CompanyID company);
CommandCost CheckOwnership(Owner owner, TileIndex tile = {});

extern CompanyID _local_company;
extern "C" CompanyID _current_company; ///< Company currently doing an action. Rust's static (company_func.rs), read and written in place.

extern TypedIndexContainer<std::array<Colours, MAX_COMPANIES>, CompanyID> &_company_colours;
extern "C" RustVector<uint8_t> _company_manager_face; ///< For company manager face storage in openttd.cfg: Rust's static (company_func.rs).

extern "C" PaletteID OPENTTD_RUST_CALL openttd_rust_get_company_palette(uint8_t company);
/** The face of `company_func.rs`. */
inline PaletteID GetCompanyPalette(CompanyID company) { return openttd_rust_get_company_palette(company.base()); }

extern "C" uint32_t OPENTTD_RUST_CALL openttd_rust_get_params_for_owned_by(uint8_t owner, uint32_t tile, uint64_t *values);
/** The face of `company_func.rs`, for the land information window. */
inline std::array<StringParameter, 2> GetParamsForOwnedBy(Owner owner, TileIndex tile)
{
	uint64_t values[2];
	if (openttd_rust_get_params_for_owned_by(owner.base(), tile.base(), values) == 1) return {values[0], std::monostate{}};
	return {values[0], values[1]};
}

/**
 * Is the current company the local company?
 * @return \c true of the current company is the local company, \c false otherwise.
 */
inline bool IsLocalCompany()
{
	return _local_company == _current_company;
}

#endif /* COMPANY_FUNC_H */
