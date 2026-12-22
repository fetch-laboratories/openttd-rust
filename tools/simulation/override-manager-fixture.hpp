/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The override managers a fixture calls, in both roles. The original's are C++ objects with
 * member functions; the candidate's are Rust records (override_manager.rs) whose searches and
 * writes are exports. IndustryOverrideManager overrides GetID, so the candidate's industry
 * manager takes its own export. Both roles read and write `mappings` in place.
 */
#ifndef OVERRIDE_MANAGER_FIXTURE_HPP
#define OVERRIDE_MANAGER_FIXTURE_HPP
#include "newgrf_commons.h"
#ifdef WITH_RUST
extern "C" {
void openttd_rust_override_add(OverrideManagerBase *, uint16_t, uint32_t, uint32_t);
void openttd_rust_override_reset_mapping(OverrideManagerBase *);
}
inline uint16_t FixtureOverrideGetID(const OverrideManagerBase &manager, uint16_t local_id, uint32_t grfid)
{
	return (&manager == &_industry_mngr ? openttd_rust_industry_definition_id : openttd_rust_override_get)(&manager, local_id, grfid);
}
inline uint32_t FixtureOverrideGetGRFID(const OverrideManagerBase &manager, uint16_t id) { return manager.mappings[id].grfid; }
inline uint16_t FixtureOverrideGetSubstituteID(const OverrideManagerBase &manager, uint16_t id) { return manager.mappings[id].substitute_id; }
inline void FixtureOverrideAdd(OverrideManagerBase &manager, uint16_t local_id, uint32_t grfid, uint type) { openttd_rust_override_add(&manager, local_id, grfid, type); }
inline void FixtureOverrideResetMapping(OverrideManagerBase &manager) { openttd_rust_override_reset_mapping(&manager); }
#else
inline uint16_t FixtureOverrideGetID(const OverrideManagerBase &manager, uint16_t local_id, uint32_t grfid) { return manager.GetID(local_id, grfid); }
inline uint32_t FixtureOverrideGetGRFID(const OverrideManagerBase &manager, uint16_t id) { return manager.GetGRFID(id); }
inline uint16_t FixtureOverrideGetSubstituteID(const OverrideManagerBase &manager, uint16_t id) { return manager.GetSubstituteID(id); }
inline void FixtureOverrideAdd(OverrideManagerBase &manager, uint16_t local_id, uint32_t grfid, uint type) { manager.Add(local_id, grfid, type); }
inline void FixtureOverrideResetMapping(OverrideManagerBase &manager) { manager.ResetMapping(); }
#endif
#endif /* OVERRIDE_MANAGER_FIXTURE_HPP */
