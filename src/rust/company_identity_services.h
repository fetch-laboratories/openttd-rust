/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_identity_services.h Canonical native company identity fields. */
#ifndef RUST_COMPANY_IDENTITY_SERVICES_H
#define RUST_COMPANY_IDENTITY_SERVICES_H
#include "company_identity_ffi.h"
#include "../company_base.h"
#include "../company_func.h"
#include "../company_manager_face.h"
#include "../vehicle_func.h"
#include "services_cargo.h"
inline void OPENTTD_RUST_CALL Identity_admin_update(const Company *c) noexcept { CompanyAdminUpdate(c); }
inline CompanyManagerFace * OPENTTD_RUST_CALL Identity_face(Company *c) noexcept { return &c->face; }
inline bool OPENTTD_RUST_CALL Identity_is_freight(uint8_t cargo_type) noexcept { return RustCargoSpec(cargo_type)->is_freight; }
inline void OPENTTD_RUST_CALL Identity_reset_colourmap() noexcept { ResetVehicleColourMap(); }
inline uint8_t OPENTTD_RUST_CALL Face_offset(const FaceVar *v) noexcept { return v->offset; }
inline uint8_t OPENTTD_RUST_CALL Face_length(const FaceVar *v) noexcept { return v->length; }
inline uint8_t OPENTTD_RUST_CALL Face_valid_values(const FaceVar *v) noexcept { return v->valid_values; }
inline uint8_t OPENTTD_RUST_CALL Face_type(const FaceVar *v) noexcept { return to_underlying(v->type); }
inline OpenTTDFaceVarToggle OPENTTD_RUST_CALL Face_data(const FaceVar *v) noexcept { const auto &[off, on] = std::get<std::pair<uint64_t, uint64_t>>(v->data); return {off, on}; }
inline uint32_t OPENTTD_RUST_CALL Face_count() noexcept { return GetNumCompanyManagerFaceStyles(); }
inline OpenTTDFaceVars OPENTTD_RUST_CALL Face_vars(uint32_t style) noexcept { auto vars = GetCompanyManagerFaceVars(style); return {vars.data(), vars.size()}; }
inline const FaceVar * OPENTTD_RUST_CALL Face_at(const FaceVar *vars, size_t i) noexcept { return &vars[i]; }
inline const FaceSpec * OPENTTD_RUST_CALL Face_spec(uint32_t style) noexcept { return GetCompanyManagerFaceSpec(style); }
inline void OPENTTD_RUST_CALL Face_set_style(CompanyManagerFace *face, uint32_t style) noexcept { face->style = style; }
inline void OPENTTD_RUST_CALL Face_set_style_label(CompanyManagerFace *face, const FaceSpec *spec) noexcept { face->style_label = spec->label; }
inline uint32_t OPENTTD_RUST_CALL Face_style(const CompanyManagerFace *face) noexcept { return face->style; }
inline uint32_t * OPENTTD_RUST_CALL Face_bits(CompanyManagerFace *face) noexcept { return &face->bits; }
#endif
