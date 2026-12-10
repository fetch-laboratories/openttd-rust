/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_bytereader_services.h Checked native reads for synchronous Rust property parsers. */
#ifndef RUST_NEWGRF_BYTEREADER_SERVICES_H
#define RUST_NEWGRF_BYTEREADER_SERVICES_H

#include "../newgrf/newgrf_bytereader.h"
#include "../newgrf/newgrf_internal.h"
#include "newgrf_bytereader_ffi.h"

/* Failure preserves the native cursor movement and partial effects, leaving its
 * output untouched. The failure returns through Rust; no ByteReader borrow survives
 * another parser call. */
template <typename Action>
inline bool RustGRFReadChecked(Action &&action) noexcept
{
	try {
		action();
		return true;
	} catch (const OTTDByteReaderSignal &) {
		return false;
	}
}

static_assert(sizeof(ByteReader) <= sizeof(OpenTTDByteReaderStorage));
static_assert(alignof(ByteReader) <= alignof(OpenTTDByteReaderStorage));
static_assert(std::is_trivially_destructible_v<ByteReader>);
inline ByteReader *RustGRFConstructReader(OpenTTDByteReaderStorage *storage, const uint8_t *data, size_t len) noexcept { return std::construct_at(reinterpret_cast<ByteReader *>(storage), data, len); }
inline bool RustGRFHasData(ByteReader *reader, size_t count) noexcept { return reader->HasData(count); }
inline bool RustGRFPeekDWord(ByteReader *reader, uint32_t *value) noexcept { return RustGRFReadChecked([&] { *value = reader->PeekDWord(); }); }
inline bool RustGRFReadBytes(ByteReader *reader, size_t count, const uint8_t **value) noexcept { return RustGRFReadChecked([&] { *value = reader->ReadBytes(count); }); }

inline bool RustGRFReadByte(ByteReader *reader, uint8_t *value) noexcept
{
	return RustGRFReadChecked([&] { *value = reader->ReadByte(); });
}

inline bool RustGRFReadWord(ByteReader *reader, uint16_t *value) noexcept
{
	return RustGRFReadChecked([&] { *value = reader->ReadWord(); });
}

inline bool RustGRFReadDWord(ByteReader *reader, uint32_t *value) noexcept
{
	return RustGRFReadChecked([&] { *value = reader->ReadDWord(); });
}

inline bool RustGRFSkipBytes(ByteReader *reader, size_t size) noexcept
{
	return RustGRFReadChecked([&] { reader->Skip(size); });
}

inline void RustGRFAssignBadges(std::vector<BadgeID> *badges, const BadgeID *items, size_t count) noexcept
{
	if (count == 0) {
		badges->clear();
	} else {
		badges->assign(items, items + count);
	}
}

inline bool RustGRFReadBadgeIDs(ByteReader *reader, GrfSpecFeature feature, uint16_t count, BadgeID *items, size_t *size) noexcept
{
	return RustGRFReadChecked([&] {
		auto list = ReadBadgeList(*reader, feature, count);
		std::ranges::copy(list, items);
		*size = list.size();
	});
}

inline bool RustGRFSkipBadgeList(ByteReader *reader) noexcept
{
	return RustGRFReadChecked([&] { SkipBadgeList(*reader); });
}

inline const OpenTTDByteReaderServices &GetRustByteReaderServices() noexcept
{
	static const OpenTTDByteReaderServices services{
		.construct = RustGRFConstructReader,
		.has_data = RustGRFHasData,
		.peek_dword = RustGRFPeekDWord,
		.read_bytes = RustGRFReadBytes,
		.read_byte = RustGRFReadByte,
		.read_word = RustGRFReadWord,
		.read_dword = RustGRFReadDWord,
		.skip = RustGRFSkipBytes,
		.assign_badges = RustGRFAssignBadges,
		.read_badge_ids = RustGRFReadBadgeIDs,
		.skip_badges = RustGRFSkipBadgeList,
	};
	return services;
}

[[noreturn]] inline void RustGRFRethrowReadError()
{
	throw OTTDByteReaderSignal();
}

#endif /* RUST_NEWGRF_BYTEREADER_SERVICES_H */
