/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * A GRFFile a fixture builds, in both roles. The original's GRFFile is a C++ struct with
 * default member values; the candidate's is a Rust record (newgrf.rs) with none, whose
 * vectors Rust frees. FixtureGRFFile starts zeroed and frees its specs and vectors in the
 * candidate, FixtureAssign copies a list into a member by its elements, and FixtureGetParam
 * is GRFFile::GetParam's bounds-checked read. The badges are a Rust record and vector in the
 * candidate (newgrf_badge.rs): FixtureGetOrCreateBadge, FixtureGetBadgeByLabel,
 * FixtureBadgeSpriteGroup and FixtureBadgeLabel stand for the original functions and member
 * types the candidate no longer declares.
 */
#ifndef GRF_FILE_FIXTURE_HPP
#define GRF_FILE_FIXTURE_HPP
#include "newgrf.h"
#include "newgrf_badge.h"
#include <algorithm>
#include <optional>
#ifdef WITH_RUST
#include "rust/services_ffi.h"
extern "C" {
void openttd_test_grf_file_drop(const OpenTTDSharedServices *, GRFFile *);
void openttd_test_u32_vector_assign(RustVector<uint32_t> *, const uint32_t *, size_t);
}
/** The candidate's record, zeroed, which deletes its specs and frees its vectors. */
struct FixtureGRFFile : GRFFile {
	FixtureGRFFile() : GRFFile{} {}
	FixtureGRFFile(const FixtureGRFFile &) = delete;
	FixtureGRFFile &operator=(const FixtureGRFFile &) = delete;
	~FixtureGRFFile() { openttd_test_grf_file_drop(&GetRustSharedServices(), this); }
};
/** Assign `values` to a vector member of 32-bit elements, element by element. */
template <typename T, typename R>
inline void FixtureAssign(RustVector<T> &member, const R &values)
{
	static_assert(sizeof(T) == sizeof(uint32_t));
	std::vector<T> copy(std::begin(values), std::end(values));
	openttd_test_u32_vector_assign(reinterpret_cast<RustVector<uint32_t> *>(&member), reinterpret_cast<const uint32_t *>(copy.data()), copy.size());
}
template <typename T>
inline void FixtureAssign(RustVector<T> &member, std::initializer_list<T> values) { FixtureAssign(member, std::vector<T>(values)); }
extern "C" uint32_t openttd_rust_badge_get_or_create(const uint8_t *, size_t);
/** GetOrCreateBadge(label).index: the index of the badge with `label`, created if absent. */
inline BadgeID FixtureGetOrCreateBadge(std::string_view label) { return BadgeID{openttd_rust_badge_get_or_create(reinterpret_cast<const uint8_t *>(label.data()), label.size())}; }
/** GetBadgeByLabel: the badge with `label`, or nullptr. */
inline const Badge *FixtureGetBadgeByLabel(std::string_view label)
{
	for (const Badge &badge : GetBadges()) {
		if (RustBytesView(badge.label) == label) return &badge;
	}
	return nullptr;
}
/** `badge.grf_prop.GetSpriteGroup(feature)`. */
inline const SpriteGroup *FixtureBadgeSpriteGroup(const Badge &badge, GrfSpecFeature feature) { return GetSpriteGroup(badge.grf_prop, feature); }
/** `badge.label`. */
inline std::string_view FixtureBadgeLabel(const Badge &badge) { return RustBytesView(badge.label); }
/** GetFileByGRFID: the loaded file with `grfid`, or nullptr. */
inline GRFFile *GetFileByGRFID(uint32_t grfid)
{
	for (const GRFFile &file : GetAllGRFFiles()) {
		if (file.grfid == grfid) return const_cast<GRFFile *>(&file);
	}
	return nullptr;
}
#else
using FixtureGRFFile = GRFFile;
inline BadgeID FixtureGetOrCreateBadge(std::string_view label) { return GetOrCreateBadge(label).index; }
inline const Badge *FixtureGetBadgeByLabel(std::string_view label) { return GetBadgeByLabel(label); }
inline const SpriteGroup *FixtureBadgeSpriteGroup(const Badge &badge, GrfSpecFeature feature) { return badge.grf_prop.GetSpriteGroup(feature); }
inline std::string_view FixtureBadgeLabel(const Badge &badge) { return badge.label; }
template <typename V, typename R>
inline void FixtureAssign(V &member, const R &values) { member.assign(std::begin(values), std::end(values)); }
template <typename V, typename T>
inline void FixtureAssign(V &member, std::initializer_list<T> values) { member.assign(values.begin(), values.end()); }
#endif
/** `file.language_map.find(lang)`: the file's map of the language, or nullptr. */
inline const LanguageMap *FixtureLanguageMap(const GRFFile &file, uint8_t lang)
{
#ifdef WITH_RUST
	auto it = std::ranges::find(file.language_map, lang, &GRFFileLanguageMapping::first);
#else
	auto it = file.language_map.find(lang);
#endif
	return it == std::end(file.language_map) ? nullptr : &it->second;
}
/** `file.badge_map.find(id)`: the global badge of the file's local badge, if any. */
inline std::optional<BadgeID> FixtureBadgeMap(const GRFFile &file, uint16_t id)
{
#ifdef WITH_RUST
	auto it = std::ranges::find(file.badge_map, id, &GRFFileBadgeMapping::first);
#else
	auto it = file.badge_map.find(id);
#endif
	if (it == std::end(file.badge_map)) return std::nullopt;
	return it->second;
}
/** `_loaded_newgrf_features.has_2CC`, which the candidate's Rust record names `has_2cc`. */
inline bool FixtureHas2CC()
{
#ifdef WITH_RUST
	return _loaded_newgrf_features.has_2cc;
#else
	return _loaded_newgrf_features.has_2CC;
#endif
}
/** GRFFile::GetParam: parameter `number` of the file, or 0 past its parameters. */
inline uint32_t FixtureGetParam(const GRFFile &file, uint number) { return number < std::size(file.param) ? file.param[number] : 0; }
#endif /* GRF_FILE_FIXTURE_HPP */
