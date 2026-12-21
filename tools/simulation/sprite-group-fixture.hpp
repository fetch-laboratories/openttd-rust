/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The sprite groups a fixture builds, in both roles. The original's groups are C++ pool items
 * with constructors, a virtual Resolve and std::vector members; the candidate's are Rust records
 * (newgrf_spritegroup.rs) that start with a SpriteGroup header, allocated in Rust's pool, whose
 * RustVector members Rust frees. Each helper is the original expression in the reference role:
 * FixtureNew is `new T(...)`, FixtureDelete `delete`, FixtureGroupPtr a std::unique_ptr,
 * FixtureStack a group on the stack, FixtureBase the conversion to `const SpriteGroup *`,
 * FixtureAssign, FixturePush and FixtureClear the vector members' assign, push_back and clear,
 * FixtureCopy a copy of a vector member,
 * FixtureAs a dynamic_cast, FixtureNativeSpriteGroup the base of a fixture's own group with its
 * Resolve, FixtureResolve SpriteGroup::Resolve, FixtureNfoLine the header's nfo_line, and FixtureGroupIndex, FixtureGroupCount,
 * FixtureGroupPoolSize, FixtureGetGroup and FixtureCanAllocateGroups the pool's reads.
 */
#ifndef SPRITE_GROUP_FIXTURE_HPP
#define SPRITE_GROUP_FIXTURE_HPP
/* A native test in src/tests finds the game's headers by their path. */
#if __has_include("newgrf_spritegroup.h")
#include "newgrf_spritegroup.h"
#else
#include "../../src/newgrf_spritegroup.h"
#endif
#include <memory>
#include <span>
#include <vector>
#ifdef WITH_RUST
#include "../../src/rust/pool_ffi.h"
#include "../../src/rust/services_ffi.h"
extern "C" {
SpriteGroup *openttd_test_sprite_group_new(const OpenTTDSharedServices *, SpriteGroupKind);
void openttd_test_sprite_group_delete(SpriteGroup *);
void openttd_test_sprite_group_drop(SpriteGroup *);
const RustPoolDescriptor *openttd_test_sprite_group_pool();
uint8_t openttd_test_sprite_group_can_allocate(size_t);
void openttd_test_vector_assign(void *, const void *, size_t, size_t, size_t);
}
template <typename T> constexpr SpriteGroupKind FIXTURE_GROUP_KIND = SpriteGroupKind::Native;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<RealSpriteGroup> = SpriteGroupKind::Real;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<DeterministicSpriteGroup> = SpriteGroupKind::Deterministic;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<RandomizedSpriteGroup> = SpriteGroupKind::Randomized;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<CallbackResultSpriteGroup> = SpriteGroupKind::Callback;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<ResultSpriteGroup> = SpriteGroupKind::Result;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<TileLayoutSpriteGroup> = SpriteGroupKind::Layout;
template <> constexpr SpriteGroupKind FIXTURE_GROUP_KIND<IndustryProductionSpriteGroup> = SpriteGroupKind::Production;
/** The arguments of the original constructors: a callback result's value, and a result's sprite and count. */
template <typename T> inline void FixtureConstruct(T &) {}
inline void FixtureConstruct(CallbackResultSpriteGroup &group, CallbackResult value) { group.result = value; }
inline void FixtureConstruct(ResultSpriteGroup &group, SpriteID sprite, uint8_t num_sprites) { group.sprite = sprite; group.num_sprites = num_sprites; }
/** `new T(args...)`: a group of the pool. */
template <typename T, typename... Args>
inline T *FixtureNew(Args... args)
{
	T *group = reinterpret_cast<T *>(openttd_test_sprite_group_new(&GetRustSharedServices(), FIXTURE_GROUP_KIND<T>));
	FixtureConstruct(*group, args...);
	return group;
}
/** A kind's pointer as `const SpriteGroup *`: its header. */
inline const SpriteGroup *FixtureBase(const SpriteGroup *group) { return group; }
template <typename T> requires (!std::is_base_of_v<SpriteGroup, T>)
inline const SpriteGroup *FixtureBase(const T *group) { return group == nullptr ? nullptr : &group->base; }
/** `delete group`. */
inline void FixtureDelete(const SpriteGroup *group) { if (group != nullptr) openttd_test_sprite_group_delete(const_cast<SpriteGroup *>(group)); }
template <typename T> requires (!std::is_base_of_v<SpriteGroup, T>)
inline void FixtureDelete(const T *group) { FixtureDelete(FixtureBase(group)); }
struct FixtureGroupDeleter {
	template <typename T> void operator()(T *group) const { FixtureDelete(group); }
};
/** A group on the stack, unpooled in both roles: the record, whose members it frees. */
template <typename T>
struct FixtureStack : T {
	template <typename... Args>
	explicit FixtureStack(Args... args) : T{}
	{
		this->base.index = UINT32_MAX;
		this->base.kind = FIXTURE_GROUP_KIND<T>;
		FixtureConstruct(static_cast<T &>(*this), args...);
	}
	FixtureStack(const FixtureStack &) = delete;
	FixtureStack &operator=(const FixtureStack &) = delete;
	~FixtureStack() { openttd_test_sprite_group_drop(&this->base); }
};
/** Assign `values` to a vector member of plain elements, element by element. */
template <typename T, typename R>
inline void FixtureAssign(RustVector<T> &member, const R &values)
{
	std::vector<T> copy(std::begin(values), std::end(values));
	openttd_test_vector_assign(&member, copy.data(), copy.size(), sizeof(T), alignof(T));
}
template <typename T>
inline void FixtureAssign(RustVector<T> &member, std::initializer_list<std::type_identity_t<T>> values) { FixtureAssign(member, std::vector<T>(values)); }
/** A copy of a vector member's elements; an empty member's items are no array to iterate. */
template <typename T>
inline std::vector<T> FixtureCopy(const RustVector<T> &member) { return member.empty() ? std::vector<T>{} : std::vector<T>(member.begin(), member.end()); }
/** `member.push_back(value)`. */
template <typename T>
inline void FixturePush(RustVector<T> &member, const std::type_identity_t<T> &value)
{
	std::vector<T> copy = FixtureCopy(member);
	copy.push_back(value);
	FixtureAssign(member, copy);
}
/** `member.clear()`. */
template <typename T>
inline void FixtureClear(RustVector<T> &member) { FixtureAssign(member, std::span<const T>{}); }
/** `dynamic_cast<const T *>(group)`: the record of kind T, or nullptr. */
template <typename T>
inline const T *FixtureAs(const SpriteGroup *group) { return group != nullptr && group->kind == FIXTURE_GROUP_KIND<T> ? reinterpret_cast<const T *>(group) : nullptr; }
/** The base of a fixture's own group with its virtual Resolve. */
using FixtureNativeSpriteGroup = NativeSpriteGroup;
/** `SpriteGroup::Resolve(group, object, top_level)`. */
inline ResolverResult FixtureResolve(const SpriteGroup *group, ResolverObject &object, bool top_level = true) { return ResolveSpriteGroup(group, object, top_level); }
/** `group->index`. */
inline uint32_t FixtureGroupIndex(const SpriteGroup *group) { return group->index; }
/** `group->nfo_line`, writable. */
template <typename T> requires (!std::is_base_of_v<SpriteGroup, T>)
inline uint32_t &FixtureNfoLine(T *group) { return group->base.nfo_line; }
/** `SpriteGroup::GetNumItems()` and `SpriteGroup::GetPoolSize()`. */
inline size_t FixtureGroupCount() { return openttd_test_sprite_group_pool()->items; }
inline size_t FixtureGroupPoolSize() { return openttd_test_sprite_group_pool()->first_unused; }
/** `SpriteGroup::GetIfValid(index)`. */
inline const SpriteGroup *FixtureGetGroup(size_t index)
{
	const RustPoolDescriptor *pool = openttd_test_sprite_group_pool();
	return index < pool->first_unused ? static_cast<const SpriteGroup *>(pool->slots[index].record) : nullptr;
}
/** `SpriteGroup::CanAllocateItem(n)`. */
inline bool FixtureCanAllocateGroups(size_t n = 1) { return openttd_test_sprite_group_can_allocate(n) != 0; }
#else
template <typename T, typename... Args>
inline T *FixtureNew(Args... args) { return new T(args...); }
inline const SpriteGroup *FixtureBase(const SpriteGroup *group) { return group; }
inline void FixtureDelete(const SpriteGroup *group) { delete group; }
struct FixtureGroupDeleter {
	template <typename T> void operator()(T *group) const { delete group; }
};
template <typename T>
using FixtureStack = T;
template <typename V, typename R>
inline void FixtureAssign(V &member, const R &values) { member.assign(std::begin(values), std::end(values)); }
template <typename V>
inline void FixtureAssign(V &member, std::initializer_list<typename V::value_type> values) { member.assign(values.begin(), values.end()); }
template <typename V>
inline V FixtureCopy(const V &member) { return member; }
template <typename V>
inline void FixturePush(V &member, const typename V::value_type &value) { member.push_back(value); }
template <typename V>
inline void FixtureClear(V &member) { member.clear(); }
template <typename T>
inline const T *FixtureAs(const SpriteGroup *group) { return dynamic_cast<const T *>(group); }
using FixtureNativeSpriteGroup = SpriteGroup;
inline ResolverResult FixtureResolve(const SpriteGroup *group, ResolverObject &object, bool top_level = true) { return SpriteGroup::Resolve(group, object, top_level); }
inline uint32_t FixtureGroupIndex(const SpriteGroup *group) { return group->index.base(); }
inline uint32_t &FixtureNfoLine(SpriteGroup *group) { return group->nfo_line; }
inline size_t FixtureGroupCount() { return SpriteGroup::GetNumItems(); }
inline size_t FixtureGroupPoolSize() { return SpriteGroup::GetPoolSize(); }
inline const SpriteGroup *FixtureGetGroup(size_t index) { return SpriteGroup::GetIfValid(index); }
inline bool FixtureCanAllocateGroups(size_t n = 1) { return SpriteGroup::CanAllocateItem(n); }
#endif
/** `group->ProcessRegisters(object, stage)`. */
inline SpriteLayoutProcessor FixtureProcessRegisters(const TileLayoutSpriteGroup *group, const ResolverObject &object, uint8_t *stage)
{
#ifdef WITH_RUST
	return ProcessRegisters(*group, object, stage);
#else
	return group->ProcessRegisters(object, stage);
#endif
}
/** `std::unique_ptr<T>` of a group of the pool, and `std::make_unique<T>(args...)`. */
template <typename T>
using FixtureGroupPtr = std::unique_ptr<T, FixtureGroupDeleter>;
template <typename T, typename... Args>
inline FixtureGroupPtr<T> FixtureMakeUnique(Args... args) { return FixtureGroupPtr<T>(FixtureNew<T>(args...)); }
#endif /* SPRITE_GROUP_FIXTURE_HPP */
