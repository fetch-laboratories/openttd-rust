/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The object specs a fixture reads and edits and the objects it reads, in both roles. The original's ObjectSpec has
 * member functions and a static Get; the candidate's is a Rust record (newgrf_object.rs) whose
 * functions are newgrf_object.h's free functions. Both roles get the candidate's names. Field
 * reads and writes stay in place, and a spec a console dresses holds no badges, so a byte copy
 * restores it. The objects and their pool are Rust's too (object_base.rs); both roles get one
 * name for each pool operation the consoles use.
 */
#ifndef OBJECT_SPEC_FIXTURE_HPP
#define OBJECT_SPEC_FIXTURE_HPP
#include "newgrf_object.h"
#include "object_base.h"
#ifdef WITH_RUST
inline auto FixtureObjects() { return _object_pool.Iterate(); }
inline size_t FixtureObjectCount() { return _object_pool.GetNumItems(); }
inline uint16_t FixtureObjectTypeCount(ObjectType type) { return openttd_rust_object_count(type); }
inline bool FixtureCanAllocateObject() { return openttd_rust_pool_can_allocate(openttd_rust_object_pool(), 1) != 0; }
#else
inline Object *GetObjectByTile(TileIndex tile) { return Object::GetByTile(tile); }
inline auto FixtureObjects() { return Object::Iterate(); }
inline size_t FixtureObjectCount() { return Object::GetNumItems(); }
inline uint16_t FixtureObjectTypeCount(ObjectType type) { return Object::GetTypeCount(type); }
inline bool FixtureCanAllocateObject() { return Object::CanAllocateItem(); }
inline const ObjectSpec *GetObjectSpec(ObjectType index) { return ObjectSpec::Get(index); }
inline const ObjectSpec *GetObjectSpecByTile(TileIndex tile) { return ObjectSpec::GetByTile(tile); }
inline bool IsObjectSpecEnabled(const ObjectSpec *spec) { return spec->IsEnabled(); }
inline bool IsObjectSpecEverAvailable(const ObjectSpec *spec) { return spec->IsEverAvailable(); }
inline bool WasObjectSpecEverAvailable(const ObjectSpec *spec) { return spec->WasEverAvailable(); }
inline bool IsObjectSpecAvailable(const ObjectSpec *spec) { return spec->IsAvailable(); }
#endif
#endif /* OBJECT_SPEC_FIXTURE_HPP */
