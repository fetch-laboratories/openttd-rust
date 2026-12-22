/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry_adapter.hpp The builder owner and a nonowning view of the industry registry. */
#ifndef RUST_INDUSTRY_ADAPTER_HPP
#define RUST_INDUSTRY_ADAPTER_HPP
#include "industry_ffi.h"
#include <memory>
using RustIndustryBuilderOwner = std::unique_ptr<OpenTTDIndustryBuilder, decltype(&openttd_rust_industry_builder_destroy)>;
OpenTTDIndustryBuilder *RustIndustryBuilderState() noexcept;
/** Nonowning facade for the canonical ascending IndustryID registry. */
struct RustIndustryRegistry {
	uint8_t type = 0;
	OpenTTDIndustrySlots View() const { return openttd_rust_industry_registry_view(RustIndustryBuilderState(), this->type); }
	size_t size() const { return this->View().size; }
	void clear() { openttd_rust_industry_registry_clear(RustIndustryBuilderState(), this->type); }
};
#endif
