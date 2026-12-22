/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file history_ffi.h Direct queries on native history ranges and canonical elements. */
#ifndef RUST_HISTORY_FFI_H
#define RUST_HISTORY_FFI_H
#include <stdint.h>
#include <stdbool.h>
struct HistoryRange;
struct IndustryAcceptedHistory;
struct IndustryProducedHistory;
struct OpenTTDTownSuppliedHistory;
#ifdef __cplusplus
extern "C" {
#endif

/** Ranges form a live immutable acyclic chain with the original index/divisor/shift
 * preconditions. Arrays contain HISTORY_RECORDS initialized elements in their
 * canonical layout. Result may alias an element. Calls allocate nothing and retain
 * no pointers; an age past the range takes the native NOT_REACHED. */
uint8_t openttd_rust_history_is_valid(uint64_t mask, const HistoryRange *hr, uint32_t age) noexcept;
uint8_t openttd_rust_history_get_accepted(const IndustryAcceptedHistory *history, uint64_t mask, const HistoryRange *hr, uint32_t age, IndustryAcceptedHistory *result) noexcept;
uint8_t openttd_rust_history_get_produced(const IndustryProducedHistory *history, uint64_t mask, const HistoryRange *hr, uint32_t age, IndustryProducedHistory *result) noexcept;
uint8_t openttd_rust_history_get_town(const OpenTTDTownSuppliedHistory *history, uint64_t mask, const HistoryRange *hr, uint32_t age, OpenTTDTownSuppliedHistory *result) noexcept;
#ifdef __cplusplus
}
#endif
#endif /* RUST_HISTORY_FFI_H */
