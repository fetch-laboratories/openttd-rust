/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The depots a fixture reads in both roles. The candidate's are Rust records
 * (depot_base.rs) read through a view of the pool.
 */
#ifndef DEPOT_SIGN_FIXTURE_HPP
#define DEPOT_SIGN_FIXTURE_HPP
#include "depot_base.h"
#ifdef WITH_RUST
inline auto FixtureDepots() { return _depot_pool.Iterate(); }
#else
inline auto FixtureDepots() { return Depot::Iterate(); }
#endif
#endif /* DEPOT_SIGN_FIXTURE_HPP */
