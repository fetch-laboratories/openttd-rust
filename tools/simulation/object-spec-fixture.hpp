/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The object specs a fixture reads and edits, in both roles. The original's ObjectSpec has
 * member functions and a static Get; the candidate's is a Rust record (newgrf_object.rs) whose
 * functions are newgrf_object.h's free functions. Both roles get the candidate's names. Field
 * reads and writes stay in place, and a spec a console dresses holds no badges, so a byte copy
 * restores it.
 */
#ifndef OBJECT_SPEC_FIXTURE_HPP
#define OBJECT_SPEC_FIXTURE_HPP
#include "newgrf_object.h"
#ifndef WITH_RUST
inline const ObjectSpec *GetObjectSpec(ObjectType index) { return ObjectSpec::Get(index); }
inline const ObjectSpec *GetObjectSpecByTile(TileIndex tile) { return ObjectSpec::GetByTile(tile); }
inline bool IsObjectSpecEnabled(const ObjectSpec *spec) { return spec->IsEnabled(); }
inline bool IsObjectSpecEverAvailable(const ObjectSpec *spec) { return spec->IsEverAvailable(); }
inline bool WasObjectSpecEverAvailable(const ObjectSpec *spec) { return spec->WasEverAvailable(); }
inline bool IsObjectSpecAvailable(const ObjectSpec *spec) { return spec->IsAvailable(); }
#endif
#endif /* OBJECT_SPEC_FIXTURE_HPP */
