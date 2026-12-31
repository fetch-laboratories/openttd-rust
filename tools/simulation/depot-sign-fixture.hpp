/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The depots and signs a fixture reads, makes and deletes, in both roles. The candidate's are
 * Rust records (depot_base.rs, signs_base.rs) with no member functions, read through a view of
 * each pool; both roles get one name for each pool operation the consoles use.
 */
#ifndef DEPOT_SIGN_FIXTURE_HPP
#define DEPOT_SIGN_FIXTURE_HPP
#include "depot_base.h"
#include "signs_base.h"
#ifdef WITH_RUST
#include "rust/orders_ffi.h"
inline auto FixtureDepots() { return _depot_pool.Iterate(); }
inline auto FixtureSigns() { return _sign_pool.Iterate(); }
inline size_t FixtureSignCount() { return _sign_pool.GetNumItems(); }
inline std::string_view FixtureName(const RustVector<uint8_t> &name) { return RustBytesView(name); }
inline void FixtureDeleteSign(SignID id) { openttd_rust_sign_delete(_sign_pool.Get(id.base())); }
/** A depot in the lowest free slot, which is the one the original's new takes. */
inline Depot *FixtureNewDepot(TileIndex tile)
{
	uint16_t index = 0;
	while (_depot_pool.IsValidID(index)) ++index;
	Depot *depot = openttd_rust_depot_new(index);
	depot->xy = tile;
	depot->build_date = TimerGameCalendar::date;
	return depot;
}
inline void DeleteDepot(Depot *depot) { openttd_rust_depot_delete(depot, &GetRustOrdersLeaves()); }
#else
inline auto FixtureDepots() { return Depot::Iterate(); }
inline auto FixtureSigns() { return Sign::Iterate(); }
inline size_t FixtureSignCount() { return Sign::GetNumItems(); }
inline std::string_view FixtureName(const std::string &name) { return name; }
inline void FixtureDeleteSign(SignID id) { delete Sign::Get(id); }
inline Depot *FixtureNewDepot(TileIndex tile) { if (!Depot::CanAllocateItem()) std::abort(); return new Depot(tile); }
inline void DeleteDepot(Depot *depot) { delete depot; }
#endif
#endif /* DEPOT_SIGN_FIXTURE_HPP */
