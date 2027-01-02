/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * Object spec lookup for `newgrf-loading-console.cpp` in both roles (#1776 PR 2).
 */
#ifndef OBJECT_SPEC_FIXTURE_HPP
#define OBJECT_SPEC_FIXTURE_HPP
#include "newgrf_object.h"
#ifndef WITH_RUST
inline const ObjectSpec *GetObjectSpec(ObjectType index) { return ObjectSpec::Get(index); }
#endif
#endif /* OBJECT_SPEC_FIXTURE_HPP */
