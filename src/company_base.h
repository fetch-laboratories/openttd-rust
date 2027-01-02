/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file company_base.h Definition of stuff that is very close to a company, like the company struct itself. */

#ifndef COMPANY_BASE_H
#define COMPANY_BASE_H

#include "road_type.h"
#include "livery.h"
#include "autoreplace_type.h"
#include "tile_type.h"
#include "timer/timer_game_economy.h"
#include "settings_type.h"
#include "group.h"
#include "rust/pool.hpp"

static const Money COMPANY_MAX_LOAN_DEFAULT = INT64_MIN;

/** Statistics about the economy. */
struct CompanyEconomyEntry {
	Money income = 0; ///< The amount of income.
	Money expenses = 0; ///< The amount of expenses.
	CargoArray delivered_cargo{}; ///< The amount of delivered cargo.
	int32_t performance_history = 0; ///< Company score (scale 0-1000)
	Money company_value = 0; ///< The value of the company.
};

struct CompanyInfrastructure {
	std::array<uint32_t, RAILTYPE_END> rail{}; ///< Count of company owned track bits for each rail type.
	std::array<uint32_t, ROADTYPE_END> road{}; ///< Count of company owned track bits for each road type.
	uint32_t signal = 0; ///< Count of company owned signals.
	uint32_t water = 0; ///< Count of company owned track bits for canals.
	uint32_t station = 0; ///< Count of company owned station tiles.
	uint32_t airport = 0; ///< Count of company owned airports.

	auto operator<=>(const CompanyInfrastructure &) const = default;
};

/** The finance members of a company, a member of its Rust record. */
struct CompanyFinances {
	Money money = 0; ///< Money owned by the company.
	uint8_t money_fraction = 0; ///< Fraction of money of the company, too small to represent in #money.
	Money current_loan = 0; ///< Amount of money borrowed from the bank.
	Money max_loan = COMPANY_MAX_LOAN_DEFAULT; ///< Max allowed amount of the loan or COMPANY_MAX_LOAN_DEFAULT.
	uint8_t block_preview = 0; ///< Number of quarters that the company is not allowed to get new exclusive engine previews (see CompaniesGenStatistics).
	uint8_t months_empty = 0; ///< NOSAVE: Number of months this company has not had a client in multiplayer.
	uint8_t months_of_bankruptcy = 0; ///< Number of months that the company is unable to pay its debts
	CompanyMask bankrupt_asked{}; ///< which companies were asked about buying it?
	int16_t bankrupt_timeout = 0; ///< If bigger than \c 0, amount of time to wait for an answer on an offer to buy this company.
	Money bankrupt_value = 0;
	uint32_t terraform_limit = 0; ///< Amount of tileheights we can (still) terraform (times 65536).
	uint32_t clear_limit = 0; ///< Amount of tiles we can (still) clear (times 65536).
	uint32_t tree_limit = 0; ///< Amount of trees we can (still) plant (times 65536).
	uint32_t build_object_limit = 0; ///< Amount of tiles we can (still) build objects on (times 65536). Also applies to buying land.
	std::array<Expenses, 3> yearly_expenses{}; ///< Expenses of the company for the last three years.
	CompanyEconomyEntry cur_economy{}; ///< Economic data of the company of this quarter.
	std::array<CompanyEconomyEntry, MAX_HISTORY_QUARTERS> old_economy{}; ///< Economic data of the company of the last #MAX_HISTORY_QUARTERS quarters.
	uint8_t num_valid_stat_ent = 0; ///< Number of valid statistical entries in #old_economy.
};

#include "rust/company_ffi.h"
#include "rust/rust_vector.h"
#include "abi-record-company_manager_face.h"
#include "abi-record-company_record.h"

extern "C" {
RustPoolCore *openttd_rust_company_pool();
uint8_t openttd_rust_company_allow_list_contains(const OpenTTDCompanyRecord *, OpenTTDByteSpan);
}

struct Company;

/** The pool of companies: Rust's (`company_base::COMPANY_POOL`), read in place. */
inline const RustPoolView<Company, CompanyID> _company_pool{openttd_rust_company_pool()};

/**
 * A company of the pool. The members are the Rust record's (`OpenTTDCompanyRecord` in
 * `company_base::COMPANY_POOL`); this adds no data.
 */
struct Company : OpenTTDCompanyRecord {
	Company() = delete;
	Company(const Company &) = delete;
	Company &operator=(const Company &) = delete;
	Company(Company &&) = delete;
	Company &operator=(Company &&) = delete;

	OpenTTDCompanyRecord &Record() { return *this; }
	const OpenTTDCompanyRecord &Record() const { return *this; }
	CompanyFinances &Finances() { return this->finances; }
	const CompanyFinances &Finances() const { return this->finances; }

	/**
	 * Check whether the given public key is contained in the company's allow list.
	 * @param key The key to look for.
	 * @return \c true when the key has been found, otherwise \c false.
	 */
	bool AllowsPublicKey(std::string_view key) const { return openttd_rust_company_allow_list_contains(this, {reinterpret_cast<const uint8_t *>(key.data()), key.size()}) != 0; }

	static inline bool CanAllocateItem(size_t count = 1)
	{
		return openttd_rust_pool_can_allocate(openttd_rust_company_pool(), count) != 0;
	}

	static inline bool IsValidID(auto index) { return _company_pool.IsValidID(GetRawIndex(index)); }
	static inline Company *Get(auto index) { return _company_pool.Get(GetRawIndex(index)); }
	static inline Company *GetIfValid(auto index) { return _company_pool.GetIfValid(GetRawIndex(index)); }
	static inline size_t GetPoolSize() { return _company_pool.GetPoolSize(); }
	static inline size_t GetNumItems() { return _company_pool.GetNumItems(); }
	static inline RustPoolView<Company, CompanyID>::IterateWrapper Iterate(size_t from = 0) { return _company_pool.Iterate(from); }

	/**
	 * Is this company a valid company, controlled by the computer (a NoAI program)?
	 * @param index Index in the pool.
	 * @return \c true if it is a valid, computer controlled company, else \c false.
	 */
	static inline bool IsValidAiID(auto index)
	{
		const Company *c = Company::GetIfValid(index);
		return c != nullptr && c->is_ai;
	}

	/**
	 * Is this company a valid company, not controlled by a NoAI program?
	 * @param index Index in the pool.
	 * @return \c true if it is a valid, human controlled company, else \c false.
	 * @note If you know that \a index refers to a valid company, you can use #IsHumanID() instead.
	 */
	static inline bool IsValidHumanID(auto index)
	{
		const Company *c = Company::GetIfValid(index);
		return c != nullptr && !c->is_ai;
	}

	/**
	 * Is this company a company not controlled by a NoAI program?
	 * @param index Index in the pool.
	 * @return \c true if it is a human controlled company, else \c false.
	 * @pre \a index must be a valid CompanyID.
	 * @note If you don't know whether \a index refers to a valid company, you should use #IsValidHumanID() instead.
	 */
	static inline bool IsHumanID(auto index)
	{
		return !Company::Get(index)->is_ai;
	}

private:
	static constexpr size_t GetRawIndex(size_t index) { return index; }
	template <typename T> requires std::is_base_of_v<PoolIDBase, T>
	static constexpr size_t GetRawIndex(const T &index) { return index.base(); }
};

static_assert(sizeof(Company) == sizeof(OpenTTDCompanyRecord) && alignof(Company) == alignof(OpenTTDCompanyRecord));

#define _cur_company_tick_index (*openttd_rust_company_tick())

#endif /* COMPANY_BASE_H */
