/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_face_ffi.h The company manager face bodies, owned by Rust (`company_manager_face.rs`). */
#ifndef RUST_COMPANY_FACE_FFI_H
#define RUST_COMPANY_FACE_FFI_H
#include "call_ffi.h"
#include <cstdint>
struct CompanyManagerFace;
struct OpenTTDFaceVars;
struct Randomizer;
struct Rect;
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_draw_company_manager_face(const CompanyManagerFace *, uint8_t, const Rect *);
uint32_t OPENTTD_RUST_CALL openttd_rust_face_count();
void OPENTTD_RUST_CALL openttd_rust_face_random(CompanyManagerFace *, Randomizer *);
}
#endif
