/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object_resolver_table.h The native leaves of a C++-built ObjectResolverObject, for the files that fill and install them. */
#ifndef RUST_OBJECT_RESOLVER_TABLE_H
#define RUST_OBJECT_RESOLVER_TABLE_H
#include "object_resolver_ffi.h"
struct OpenTTDObjectResolverServices {
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	ScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	ScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
};
const OpenTTDObjectResolverServices &GetObjectResolverServices() noexcept;
#endif /* RUST_OBJECT_RESOLVER_TABLE_H */
