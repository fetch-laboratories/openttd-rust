/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_identity_services.h Canonical native company identity fields. */
#ifndef RUST_COMPANY_IDENTITY_SERVICES_H
#define RUST_COMPANY_IDENTITY_SERVICES_H
#include "company_identity_ffi.h"
#include "../company_base.h"
#include "../company_func.h"
#include "services_cargo.h"
inline void OPENTTD_RUST_CALL Identity_admin_update(OpenTTDCompany *c) noexcept { CompanyAdminUpdate(reinterpret_cast<const Company *>(c)); }
#endif
