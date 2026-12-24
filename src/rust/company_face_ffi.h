/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_face_ffi.h The company manager face bodies, owned by Rust (`company_manager_face.rs`). */
#ifndef RUST_COMPANY_FACE_FFI_H
#define RUST_COMPANY_FACE_FFI_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
struct CompanyManagerFace;
struct FaceVar;
struct OpenTTDFaceVars;
struct Randomizer;
extern "C" {
uint64_t OPENTTD_RUST_CALL openttd_rust_face_active(const CompanyManagerFace *, OpenTTDFaceVars);
void OPENTTD_RUST_CALL openttd_rust_face_change_bits(const FaceVar *, CompanyManagerFace *, int8_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_face_count();
uint32_t OPENTTD_RUST_CALL openttd_rust_face_get_bits(const FaceVar *, const CompanyManagerFace *);
uint32_t OPENTTD_RUST_CALL openttd_rust_face_mask(const CompanyManagerFace *, OpenTTDFaceVars);
uint8_t OPENTTD_RUST_CALL openttd_rust_face_parse_code(OpenTTDByteSpan, CompanyManagerFace *);
void OPENTTD_RUST_CALL openttd_rust_face_random(CompanyManagerFace *, Randomizer *);
void OPENTTD_RUST_CALL openttd_rust_face_random_bits(CompanyManagerFace *, OpenTTDFaceVars, Randomizer *);
void OPENTTD_RUST_CALL openttd_rust_face_scale(CompanyManagerFace *, OpenTTDFaceVars);
void OPENTTD_RUST_CALL openttd_rust_face_style(CompanyManagerFace *, uint32_t);
OpenTTDFaceVars OPENTTD_RUST_CALL openttd_rust_face_vars(uint32_t);
}
#endif
