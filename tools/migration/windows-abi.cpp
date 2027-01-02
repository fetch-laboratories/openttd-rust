/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file windows-abi.cpp Bounded first-32-bit layout and real C ABI call checks. */
#include "stdafx.h"
#include "autoreplace_base.h"
#include "base_media_graphics.h"
#include "base_media_music.h"
#include "base_media_sounds.h"
#include "blitter/base.hpp"
#include "cargopacket.h"
#include "command_type.h"
#include "company_base.h"
#include "company_func.h"
#include "company_manager_face.h"
#include "economy_base.h"
#include "roadstop_base.h"
#include "tests/fixture_map.hpp"
#include "ground_vehicle.hpp"
#include "industry.h"
#include "misc/history_type.hpp"
#include "network/core/address.h"
#include "table/strings.h"
#include "cargotype.h"
#include "currency.h"
#include "language.h"
#include "settings_internal.h"
#include "stringfilter_type.h"
#include "rust/abi_ffi.h"
#include "rust/builder_ffi.h"
#include "rust/byte_strings_ffi.h"
#include "rust/cargo_payment_ffi.h"
#include "rust/cargo_payment_table.h"
#include "rust/cargo_storage_ffi.h"
#include "rust/command_services_table.h"
#include "rust/consumer_ffi.h"
#include "rust/encoded_ffi.h"
#include "rust/ffi.h"
#include "rust/gfxinit_table.h"
#include "rust/generic_ffi.h"
#include "querystring_gui.h"
#include "random_access_file_type.h"
#include "rust/fileio_ffi.h"
#include "rust/math_ffi.h"
#include "rust/orders_ffi.h"
#include "rust/rail_command_ffi.h"
#include "rust/station_command_ffi.h"
#include "rust/water_command_ffi.h"
#include "rust/tunnelbridge_command_ffi.h"
#include "bridge.h"
#include "rust/road_command_ffi.h"
#include "rust/script_list_ffi.h"
#include "rust/script_list_table.h"
#include "rust/spiral_ffi.h"
#include "rust/station_service_ffi.h"
#include "newgrf_debug.h"
#include "newgrf_station.h"
#include "newgrf_roadstop.h"
#include "newgrf_airport.h"
#include "newgrf_object.h"
#include "object_base.h"
#include "depot_base.h"
#include "goal_base.h"
#include "group.h"
#include "league_base.h"
#include "signs_base.h"
#include "story_base.h"
#include "rust/string_validation_ffi.h"
#include "rust/town_founding_ffi.h"
#include "abi-table-town_founding.h"
#include "rust/town_ffi.h"
#include "town.h"
#include "rust/train_ffi.h"
#include "rust/train_reservation_ffi.h"
#include "rust/utf8_ffi.h"
#include "rust/vehicle_ffi.h"
#include "rust/vehicle_transaction_ffi.h"
#include "rust/vehicle_refit_ffi.h"
#include "rust/vehicle_visits_ffi.h"
#include "rust/vehicle_maintenance_ffi.h"
#include "rust/vehicle_services.h"
#include "window_gui.h"
#include "rust/widget_table.h"
#include "../simulation/sound-pool-fixture.hpp"
#include "abi-includes.inc"
#include "tests/abi_layout.hpp"


#include <algorithm>
#include <array>
#include <cctype>
#include <clocale>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <limits>
#include <memory>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>
#include <vector>

#define CHECK(condition) do { if (!(condition)) { std::fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); std::abort(); } } while (0)

static std::set<std::string_view> _unchecked_layouts;

/* The one table of Rust ABI layouts for FFI types; native game structure lists stay in their tests. */
static void Layout(const char *name, std::initializer_list<size_t> values)
{
	CHECK(AbiLayoutMismatch(name, values) == -1);
	CHECK(_unchecked_layouts.erase(name) == 1);
	std::printf("layout %s", name);
	for (size_t value : values) std::printf(" %zu", value);
	std::printf("\n");
}

static void Layouts()
{
/* Town and its TownCache are not standard-layout, so offsetof is conditionally supported for them. */
#if defined(__GNUC__)
#	pragma GCC diagnostic push
#	pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layouts.inc"
#if defined(__GNUC__)
#	pragma GCC diagnostic pop
#endif

	static_assert(std::is_same_v<decltype(OpenTTDAbiRecordFixture::tag), uint8_t>);
	static_assert(std::is_same_v<decltype(OpenTTDAbiRecordFixture::value), uint32_t>);
	static_assert(std::is_same_v<decltype(OpenTTDAbiRecordFixture::count), size_t>);
	static_assert(std::is_same_v<decltype(OpenTTDAbiRecordFixture::data), uint8_t *>);
	static_assert(std::is_same_v<decltype(OpenTTDAbiRecordFixture::next), const OpenTTDAbiRecordFixture *>);
	CHECK(openttd_rust_abi_layout_named("unknown", 0) == SIZE_MAX);
	CHECK(openttd_rust_abi_layout_named("OpenTTDTrainServices", SIZE_MAX) == SIZE_MAX);
	CHECK(static_cast<size_t>(PTRDIFF_MAX) == (SIZE_MAX >> 1));
	std::printf("pointer_bytes %zu sentinel %zu borrow_limit %zu\n", sizeof(void *), SIZE_MAX, static_cast<size_t>(PTRDIFF_MAX));

}

static void CheckCommandCostAbi()
{
	/* Cross-ABI CommandCost boundary: 32-bit StringID, 15-byte inline SSO, heap copy/move/drop,
	 * and allocation-free ScalarsOnly (retires with C++ CommandCost under #1780). */
	CommandCost high_err(StringID{0x87654321}, StringID{0x12345678});
	high_err.cost = -42;
	high_err.expense_type = static_cast<uint8_t>(EXPENSES_CONSTRUCTION);
	high_err.owner = 3;
	CHECK(high_err.Failed() && high_err.GetErrorMessage() == 0x87654321 && high_err.GetExtraErrorMessage() == 0x12345678);
	CHECK(high_err.GetCost() == Money(-42) && high_err.GetExpensesType() == EXPENSES_CONSTRUCTION && high_err.GetErrorOwner() == CompanyID(3));
	CHECK(high_err.encoded_message.heap.capacity == 0 && high_err.EncodedMessageView().empty());

	constexpr std::string_view sv15 = "0123456789abcde";
	constexpr std::string_view sv16 = "0123456789abcdef";
	constexpr std::string_view sv32 = "0123456789abcdef0123456789ABCDEF";
	CommandCost inline15(StringID{0x87654321});
	std::memcpy(inline15.encoded_message.inline_bytes, sv15.data(), sv15.size());
	inline15.encoded_message.inline_len = static_cast<uint8_t>(sv15.size());
	CHECK(inline15.encoded_message.heap.capacity == 0 && inline15.EncodedMessageView() == sv15);
	CommandCost inline_copy(inline15);
	CHECK(inline_copy.encoded_message.heap.capacity == 0 && inline_copy.EncodedMessageView() == sv15);
	CommandCost inline_moved(std::move(inline_copy));
	CHECK(inline_moved.encoded_message.heap.capacity == 0 && inline_moved.EncodedMessageView() == sv15);
	CHECK(inline_copy.encoded_message.heap.capacity == 0 && inline_copy.EncodedMessageView().empty());

	CommandCost heap16(StringID{0x87654321});
	RustBytesAssign(heap16.encoded_message.heap, sv16);
	CHECK(heap16.encoded_message.heap.capacity != 0 && heap16.EncodedMessageView() == sv16);

	CommandCost heap32(StringID{0x87654321}, StringID{0x12345678});
	heap32.cost = 99;
	heap32.expense_type = static_cast<uint8_t>(EXPENSES_OTHER);
	heap32.owner = 5;
	RustBytesAssign(heap32.encoded_message.heap, sv32);
	CHECK(heap32.encoded_message.heap.capacity != 0 && heap32.EncodedMessageView() == sv32);

	CommandCost heap_copy(heap32);
	CHECK(heap_copy.encoded_message.heap.capacity != 0 && heap_copy.encoded_message.heap.items != heap32.encoded_message.heap.items);
	CHECK(heap_copy.EncodedMessageView() == sv32 && heap_copy.GetErrorMessage() == 0x87654321);

	const uint8_t *moved_ptr = heap_copy.encoded_message.heap.items;
	CommandCost heap_moved(std::move(heap_copy));
	CHECK(heap_moved.encoded_message.heap.items == moved_ptr && heap_moved.EncodedMessageView() == sv32);
	CHECK(heap_copy.encoded_message.heap.capacity == 0 && heap_copy.EncodedMessageView().empty());

	heap_moved = heap16;
	CHECK(heap_moved.encoded_message.heap.capacity != 0 && heap_moved.encoded_message.heap.items != heap16.encoded_message.heap.items && heap_moved.EncodedMessageView() == sv16);
	heap_moved = inline15;
	CHECK(heap_moved.encoded_message.heap.capacity == 0 && heap_moved.EncodedMessageView() == sv15);
	heap_moved = heap32;
	CHECK(heap_moved.encoded_message.heap.capacity != 0 && heap_moved.EncodedMessageView() == sv32);
	const uint8_t *xfer_ptr = heap_moved.encoded_message.heap.items;
	heap16 = std::move(heap_moved);
	CHECK(heap16.encoded_message.heap.items == xfer_ptr && heap16.EncodedMessageView() == sv32);
	CHECK(heap_moved.encoded_message.heap.capacity == 0 && heap_moved.EncodedMessageView().empty());

	CommandCost scalars = CommandCost::ScalarsOnly(heap32);
	CHECK(scalars.Failed() && scalars.GetCost() == Money(99) && scalars.GetErrorMessage() == 0x87654321 && scalars.GetExtraErrorMessage() == 0x12345678);
	CHECK(scalars.GetExpensesType() == EXPENSES_OTHER && scalars.GetErrorOwner() == CompanyID(5));
	CHECK(scalars.encoded_message.heap.capacity == 0 && scalars.EncodedMessageView().empty());
}

static void Calls()
{
	CheckCommandCostAbi();
	const std::array<uint8_t, 8> bytes{0x10, 0x32, 0x54, 0x76, 0x98, 0xBA, 0xDC, 0xFE};
	constexpr uint64_t bits = UINT64_C(0xFEDCBA9876543210);
	auto le = openttd_rust_encode_uint_le(bits);
	CHECK(std::memcmp(le.bytes, bytes.data(), bytes.size()) == 0);
	auto number = openttd_rust_consumer_little_endian(bytes.data(), bytes.size(), 8);
	CHECK(number.value_bits == bits && number.length == 8);
	const std::string maximum = "ffffffffffffffff";
	auto integer = openttd_rust_parse_integer(reinterpret_cast<const uint8_t *>(maximum.data()), maximum.size(), 16, 64, 0, 0);
	CHECK(integer.value_bits == UINT64_MAX && integer.length == 16 && integer.error_kind == 0);
	auto empty_integer = openttd_rust_parse_integer(nullptr, 0, 10, 64, 0, 0);
	CHECK(empty_integer.length == 0 && empty_integer.error_kind == 1);
	CHECK(openttd_rust_skip_integer(nullptr, 0, 10) == 0);
	auto utf8 = openttd_rust_encode_utf8(0x1F600);
	CHECK(utf8.length == 4 && utf8.bytes[0] == 0xF0 && utf8.bytes[3] == 0x80);
	auto decoded = openttd_rust_decode_utf8(utf8.bytes, utf8.length);
	CHECK(decoded.length == 4 && decoded.codepoint == 0x1F600);
	CHECK(openttd_rust_decode_utf8(nullptr, 0).length == 0);
	auto bound = openttd_rust_consumer_bound(31, 7, SIZE_MAX);
	CHECK(bound.length == 24 && bound.position == 31 && bound.shortfall == 0);
	auto match = openttd_rust_consumer_prefix(nullptr, 0, nullptr, 0);
	CHECK(match.length == 0 && match.matched == 1);
	CHECK(openttd_rust_consumer_find(bytes.data(), bytes.size(), utf8.bytes, 1) == SIZE_MAX);
	CHECK(openttd_rust_str_compare_ignore_case(nullptr, 0, nullptr, 0, std::is_signed_v<char>, 0) == 0);
	CHECK(openttd_rust_str_contains_ignore_case(nullptr, 0, nullptr, 0, std::is_signed_v<char>) == 1);
	CHECK(openttd_rust_str_ends_with_ignore_case(nullptr, 0, nullptr, 0, std::is_signed_v<char>) == 1);
	CHECK(openttd_rust_str_starts_with_ignore_case(nullptr, 0, nullptr, 0, std::is_signed_v<char>) == 1);
	auto spiral = openttd_rust_spiral_square(10, 10, 3, 32, 32);
	CHECK(openttd_rust_spiral_end(spiral) == 0);
	spiral = openttd_rust_spiral_advance(spiral, 32, 32);
	CHECK(openttd_rust_spiral_end(spiral) == 0);
	CHECK(openttd_rust_get_partial_pixel_z(3, 12, 0) == 0);
	CHECK(openttd_rust_get_partial_pixel_z(-2, 0, 0x03) == UINT32_MAX);
	CHECK(openttd_rust_get_partial_pixel_z(0, 0, 0x10) == UINT64_MAX);
	std::printf("real_calls high_bits=%llx passed\n", static_cast<unsigned long long>(number.value_bits));
}

using EncodedOwner = std::unique_ptr<OpenTTDRustEncodedResult, decltype(&openttd_rust_encoded_destroy)>;

static void Encoded()
{
	const std::array<uint8_t, 3> bytes{'A', 0, 'B'};
	const std::array<OpenTTDRustEncodedParameter, 3> parameters{{{UINT64_MAX, nullptr, 0, 0, 1}, {0, bytes.data(), bytes.size(), 0, 2}, {0, nullptr, 0, 0, 0}}};
	std::printf("descriptor_array_alignment %zu address_mod %zu\n", alignof(OpenTTDRustEncodedParameter), reinterpret_cast<uintptr_t>(parameters.data()) % alignof(OpenTTDRustEncodedParameter));
	EncodedOwner owner(openttd_rust_encoded_serialize(42, parameters.data(), parameters.size(), 0), openttd_rust_encoded_destroy);
	auto view = openttd_rust_encoded_view(owner.get());
	std::string expected = "\xEE\x80\x81" "2a\x1E\xEE\x80\x82" "ffffffffffffffff\x1E\xEE\x80\x83";
	expected.append("A\0B", 3);
	expected.push_back('\x1E');
	CHECK(view.length == expected.size() && std::memcmp(view.bytes, expected.data(), view.length) == 0);
	std::string copied(reinterpret_cast<const char *>(view.bytes), view.length);
	owner.reset();
	CHECK(copied == expected);
	/* Byte storage is deliberately not aligned as a Rust descriptor. The boundary
	 * copies initialized field representations without any typed C++-storage borrow. */
	alignas(8) std::array<uint8_t, sizeof(parameters) + 8> storage{};
	std::memcpy(storage.data() + 1, parameters.data(), sizeof(parameters));
	auto raw = reinterpret_cast<const OpenTTDRustEncodedParameter *>(storage.data() + 1);
	CHECK(reinterpret_cast<uintptr_t>(raw) % alignof(OpenTTDRustEncodedParameter) != 0);
	owner.reset(openttd_rust_encoded_serialize(42, raw, parameters.size(), 0));
	view = openttd_rust_encoded_view(owner.get());
	CHECK(view.length == expected.size() && std::memcmp(view.bytes, expected.data(), view.length) == 0);
	owner.reset(openttd_rust_encoded_serialize(42, nullptr, 0, 0));
	view = openttd_rust_encoded_view(owner.get());
	CHECK(view.length == 5);
	owner.reset(openttd_rust_encoded_replace(reinterpret_cast<const uint8_t *>(expected.data()), expected.size(), 0, parameters[0], 0, 0));
	view = openttd_rust_encoded_view(owner.get());
	/* Original replacement does not parse a final empty record after its last separator. */
	CHECK(view.length == expected.size() - 1 && std::memcmp(view.bytes, expected.data(), view.length) == 0);
	const std::string invalid = "\xEE\x80\x80" "0\x1E\xEE\x80\x82" "10000000000000000";
	owner.reset(openttd_rust_encoded_negatives(reinterpret_cast<const uint8_t *>(invalid.data()), invalid.size()));
	view = openttd_rust_encoded_view(owner.get());
	CHECK(view.diagnostic_count == 1);
	auto diagnostic = openttd_rust_encoded_diagnostic(owner.get(), 0);
	CHECK(diagnostic.kind == 2 && diagnostic.offset == 8 && diagnostic.length == 17 && diagnostic.tail_length == 0);
	openttd_rust_encoded_destroy(nullptr);
	std::printf("encoded owners, by-value replacement/view/diagnostic and raw unaligned array passed\n");
}

static void Locale()
{
	CHECK(std::setlocale(LC_CTYPE, "C") != nullptr);
#ifdef _WIN32
	int previous = _configthreadlocale(_ENABLE_PER_THREAD_LOCALE);
	CHECK(previous != -1);
	CHECK(std::setlocale(LC_CTYPE, ".1252") != nullptr);
#endif
	const uint8_t byte = 0xC9;
	const uint8_t expected = static_cast<uint8_t>(std::tolower(static_cast<unsigned char>(byte)));
#ifdef _WIN32
	CHECK(expected == 0xE9); // A real non-C mapping is required to distinguish locale state.
#endif
	/* Rust compares through the toupper of the same locale state. */
	CHECK(openttd_rust_str_compare_ignore_case(&byte, 1, &expected, 1, 0, 0) == 0);
	std::printf("shared_locale %s lower_C9 %u\n", std::setlocale(LC_CTYPE, nullptr), static_cast<unsigned>(expected));
	CHECK(std::setlocale(LC_CTYPE, "C") != nullptr);
#ifdef _WIN32
	CHECK(_configthreadlocale(previous) != -1);
#endif
}

static void Math()
{
	/* Full uint32 input/output, including the rounded result beyond uint16. */
	CHECK(openttd_rust_int_sqrt(0) == 0);
	CHECK(openttd_rust_int_sqrt(6) == 2);
	CHECK(openttd_rust_int_sqrt(7) == 3);
	CHECK(openttd_rust_int_sqrt(UINT32_C(0x80000000)) == 46341);
	CHECK(openttd_rust_int_sqrt(UINT32_C(4294836225)) == 65535);
	CHECK(openttd_rust_int_sqrt(UINT32_MAX) == 65536);
	constexpr uint64_t bits = UINT64_C(0xFEDCBA9876543210);
	constexpr uint64_t high = UINT64_C(0x8000000000000000);
	/* The narrow signed reversed intervals intentionally retain C++ promotions. */
	CHECK(openttd_rust_soft_clamp(bits, high, UINT64_MAX, 64, 0) == bits);
	CHECK(openttd_rust_soft_clamp(0, high, UINT64_MAX, 64, 0) == high);
	CHECK(openttd_rust_soft_clamp(UINT64_MAX, 0, bits, 64, 0) == bits);
	CHECK(openttd_rust_soft_clamp(0, UINT64_MAX, 0, 64, 0) == high);
	CHECK(openttd_rust_soft_clamp(0, UINT64_MAX, UINT64_MAX - 2, 8, 1) == 126);
	CHECK(openttd_rust_soft_clamp(0, UINT64_MAX, UINT64_MAX - 2, 16, 1) == 32766);
	CHECK(openttd_rust_soft_clamp(0, 1500000000, static_cast<uint64_t>(-1500000000), 32, 1) == 0);
	CHECK(openttd_rust_soft_clamp(high, high, INT64_MAX, 64, 1) == high);
	std::printf("math int_sqrt and soft_clamp scalar high-bit, width and boundary calls passed\n");
}

static void StringValidation()
{
	static_assert(sizeof(char32_t) == sizeof(uint32_t));
	std::array<uint8_t, 4> input{13,10,0,0xFF};
	auto step = openttd_rust_validation_step(input.data(), input.size(), 15);
	CHECK(step.consumed == 1 && step.output.length == 0 && step.stopped == 0);
	step = openttd_rust_validation_step(input.data() + 1, input.size() - 1, 15);
	CHECK(step.consumed == 1 && step.output.length == 1 && step.output.bytes[0] == 10);
	step = openttd_rust_validation_step(input.data() + 2, 2, 15);
	CHECK(step.consumed == 1 && step.stopped == 1 && step.output.length == 0);
	step = openttd_rust_validation_step(input.data() + 3, 1, 255);
	CHECK(step.consumed == 1 && step.stopped == 0 && step.output.length == 0);
	std::array<uint8_t, 4> surrogate{0xED,0xA0,0x80,0};
	CHECK(openttd_rust_validation_valid(surrogate.data(), surrogate.size()) == 1);
	CHECK(openttd_rust_validation_valid(surrogate.data(), surrogate.size() - 1) == 0);
	std::array<uint8_t, 8> bytes{'a','b','c','d','e','f','g','h'};
	auto write = openttd_rust_inplace_write(bytes.data(), 0, 6, bytes.data() + 2, 4);
	CHECK(write.accepted == 1 && write.position == 4 && bytes[0] == 'c' && bytes[3] == 'f' && bytes[4] == 'e');
	write = openttd_rust_inplace_write(bytes.data(), 4, 4, input.data(), 1);
	CHECK(write.accepted == 0 && write.position == 4 && bytes[4] == 'e');
	write = openttd_rust_inplace_write(bytes.data(), 4, 1, input.data(), 1);
	CHECK(write.accepted == 1 && write.position == 5 && bytes[4] == 13);
	std::printf("string_validation historical policy, NUL, surrogate and live in-place copy passed\n");
}

/* What the stand-in for ScriptList::_get's Squirrel push recorded. */
static int64_t abi_list_pushed;

static void ScriptListControl()
{
	auto *list = openttd_rust_list_new();
	OpenTTDListControl control{};
	OpenTTDListControlInput input{};
	OpenTTDListControlAction action{};
	OpenTTDListControlStep body = nullptr;
	auto start = [&](OpenTTDListControlStep next) { body = next; control = {}; };
	auto step = [&] { body(&control, list, &input, &action); input = {}; };
	const OpenTTDScriptListServices services{
		.getinteger = [](SQVM *, int64_t idx, int64_t *i) noexcept -> int64_t { CHECK(idx == 2); *i = INT64_MIN; return 0; },
		.gettype = [](SQVM *, int64_t idx) noexcept { CHECK(idx == 2); return uint32_t{0x05000002}; },
		.pushinteger = [](SQVM *, int64_t n) noexcept { abi_list_pushed = n; },
	};
	CHECK(openttd_rust_list__get(&services, nullptr, list) == -1);
	start(openttd_rust_list__set_step); step(); CHECK(action.kind == LC_TYPE && action.a == 2);
	input.kind = 0x05000002; step(); CHECK(action.kind == LC_GET_INT);
	input.a = INT64_MIN; step(); CHECK(action.kind == LC_TYPE && action.a == 3);
	input.kind = 0x01000008; step(); CHECK(action.kind == LC_GET_BOOL);
	input.flag = UINT64_MAX; step(); CHECK(action.kind == LC_RETURN && action.a == 0);
	CHECK(openttd_rust_list_has_item(list, INT64_MIN) == 1 && openttd_rust_list_get_value(list, INT64_MIN) == 1);
	CHECK(openttd_rust_list__get(&services, nullptr, list) == 1 && abi_list_pushed == 1);
	start(openttd_rust_list_fill_list_step); step(); CHECK(action.kind == LC_TOP);
	input.a = 1; step(); CHECK(action.kind == LC_DISABLE);
	step(); CHECK(action.kind == LC_ITEM);
	input.flag = 1; step(); CHECK(action.kind == LC_INDEX);
	input.a = INT64_MAX; step(); CHECK(action.kind == LC_ITEM);
	step(); CHECK(action.kind == LC_RETURN && action.a == 0);
	CHECK(openttd_rust_list_has_item(list, INT64_MAX) == 1 && openttd_rust_list_get_value(list, INT64_MAX) == 0);
	start(openttd_rust_list_load_object_step); step(); CHECK(action.kind == LC_TYPE && action.a == -1);
	input.kind = 0x01000001; step(); CHECK(action.kind == LC_RETURN && action.a == 0);
	start(openttd_rust_list_valuate_step); step(); CHECK(action.kind == LC_TOP);
	input.a = 1; step(); CHECK(action.kind == LC_ERROR && std::string_view(reinterpret_cast<const char *>(action.message), action.message_size) == "You need to give at least a Valuator as parameter to ScriptList::Valuate");
	openttd_rust_list_destroy(list);
	std::printf("script_list control high-bit bool/key, signed missing-key and found _get, typed filtering, load rejection and error text passed\n");
}

/* Each component keeps its probes in windows-abi/NAME.inc; the generator lists every
 * fragment in abi-probes.inc, so adding a component edits no shared file here. */
static std::vector<void (*)()> &AbiProbes()
{
	static std::vector<void (*)()> probes;
	return probes;
}
#define ABI_PROBE(function) [[maybe_unused]] static const bool function##_registered = (AbiProbes().push_back(function), true)
#define ABI_PROBE_FIRST(function) [[maybe_unused]] static const bool function##_registered = (AbiProbes().insert(AbiProbes().begin(), function), true)
#include "abi-probes.inc"

int main()
{
#define Layout(name, ...) _unchecked_layouts.insert(name)
#include "abi-required-layouts.inc"
#undef Layout
	Layouts();
	for (void (*probe)() : AbiProbes()) probe();
	for (auto name : _unchecked_layouts) std::fprintf(stderr, "missing ABI layout: %s\n", name.data());
	CHECK(_unchecked_layouts.empty());

	Calls();
	Encoded();
	Locale();
	Math();
	ScriptListControl();
	StringValidation();
	std::printf("ABI audit passed\n");
}
