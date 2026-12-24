/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_saveload.h Typed native pool references for the Rust codec. */
#ifndef RUST_SERVICES_SAVELOAD_H
#define RUST_SERVICES_SAVELOAD_H

#include "environment_services.h"
#include "services_station.h"

/** Index of a pool item, for ReferenceToInt. */
template <typename T>
inline uint32_t RustSaveReferenceIndex(const void *obj) noexcept
{
	return static_cast<const T *>(obj)->index.base();
}

/** Pool item at an index, or nullptr when the index is invalid, for IntToReference. */
template <typename T>
inline void *RustSaveReferenceGet(size_t index) noexcept
{
	if (!T::IsValidID(index)) return nullptr;
	return T::Get(index);
}

#endif /* RUST_SERVICES_SAVELOAD_H */
