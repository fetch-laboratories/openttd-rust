/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_cargo.h Shared cargo leaves for synchronous Rust services. */
#ifndef RUST_SERVICES_CARGO_H
#define RUST_SERVICES_CARGO_H
#include "../cargotype.h"
#include "../economy_func.h"
#include "../newgrf_cargo.h"
#include "../newgrf_spritegroup.h"
#include "../newgrf.h"
#include "../industrytype.h"
#include "services_newgrf.h"
#include "newgrf_global_ffi.h"

/* Keep native types and source observation points. Delivery may reenter owners, so callers end their owner access first.
 * Environmental failures terminate inside these noexcept leaves. */
inline OpenTTDNewGRFCargoLabel RustCargoLabel(const std::variant<CargoLabel, MixedCargoType> &label) noexcept
{
	return std::visit([](auto value) { if constexpr (std::is_same_v<decltype(value), CargoLabel>) return OpenTTDNewGRFCargoLabel{value.base(), false}; else return OpenTTDNewGRFCargoLabel{value, true}; }, label);
}
#endif /* RUST_SERVICES_CARGO_H */
