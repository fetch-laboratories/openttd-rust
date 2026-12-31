/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file tcp_content_type.h Basic types related to the content on the content server.
 */

#ifndef NETWORK_CORE_TCP_CONTENT_TYPE_H
#define NETWORK_CORE_TCP_CONTENT_TYPE_H

#include "../../fileio_type.h"
#include "../../md5_type.h"
#include "../../rust/byte_span_ffi.h"
#include "../../rust/owned_bytes.h"
#include "../../string_type.h"
#include "../../textfile_type.h"

/** The values in the enum are important; they are used as database 'keys' */
enum ContentType : uint8_t {
	CONTENT_TYPE_BEGIN         = 1, ///< Helper to mark the begin of the types
	CONTENT_TYPE_BASE_GRAPHICS = 1, ///< The content consists of base graphics
	CONTENT_TYPE_NEWGRF        = 2, ///< The content consists of a NewGRF
	CONTENT_TYPE_AI            = 3, ///< The content consists of an AI
	CONTENT_TYPE_AI_LIBRARY    = 4, ///< The content consists of an AI library
	CONTENT_TYPE_SCENARIO      = 5, ///< The content consists of a scenario
	CONTENT_TYPE_HEIGHTMAP     = 6, ///< The content consists of a heightmap
	CONTENT_TYPE_BASE_SOUNDS   = 7, ///< The content consists of base sounds
	CONTENT_TYPE_BASE_MUSIC    = 8, ///< The content consists of base music
	CONTENT_TYPE_GAME          = 9, ///< The content consists of a game script
	CONTENT_TYPE_GAME_LIBRARY  = 10, ///< The content consists of a GS library
	CONTENT_TYPE_END,               ///< Helper to mark the end of the types
	INVALID_CONTENT_TYPE       = 0xFF, ///< Invalid/uninitialized content
};
using ContentTypes = EnumBitSet<ContentType, uint16_t, CONTENT_TYPE_END>;

/** Unique identifier for the content. */
using ContentID = uint32_t;

static constexpr ContentID INVALID_CONTENT_ID = UINT32_MAX; ///< Sentinel for invalid content.

/** The state the content can be in. */
enum class ContentInfoState : uint8_t {
	Unselected, ///< The content has not been selected
	Selected, ///< The content has been manually selected
	Autoselected, ///< The content has been selected as dependency
	AlreadyHere, ///< The content is already at the client side
	DoesNotExist, ///< The content does not exist in the content system
	Invalid, ///< The content's invalid
};

#include "abi-record-content.h"

extern "C" {
void openttd_rust_content_info_delete(OpenTTDContentInfo *info) noexcept;
OpenTTDContentInfo *openttd_rust_content_info_new() noexcept;
uint8_t openttd_rust_content_is_selected(const OpenTTDContentInfo *info) noexcept;
uint8_t openttd_rust_content_is_valid(const OpenTTDContentInfo *info) noexcept;
OpenTTDByteSpan openttd_rust_content_main_file(const OpenTTDContentInfo *info) noexcept;
Subdirectory openttd_rust_content_sub_dir(uint8_t type) noexcept;
}

/** Container for all important information about a piece of content; Rust makes, frees and declares the record. */
struct ContentInfo : OpenTTDContentInfo {
	using State = ContentInfoState;

	ContentInfo() = delete; ///< See MakeContentInfo.

	bool IsSelected() const { return openttd_rust_content_is_selected(this) != 0; }
	bool IsValid() const { return openttd_rust_content_is_valid(this) != 0; }
	std::optional<std::string> GetTextfile(TextfileType type) const;
};

static_assert(sizeof(ContentInfo) == sizeof(OpenTTDContentInfo));

/** Frees a content info Rust made. */
struct ContentInfoDeleter {
	void operator()(ContentInfo *ci) const noexcept { openttd_rust_content_info_delete(ci); }
};
/** An owned content info. */
using ContentInfoPtr = std::unique_ptr<ContentInfo, ContentInfoDeleter>;

/** std::make_unique<ContentInfo>(). */
inline ContentInfoPtr MakeContentInfo() { return ContentInfoPtr(static_cast<ContentInfo *>(openttd_rust_content_info_new())); }

/** Helper to get the subdirectory a #ContentInfo is located in. */
inline Subdirectory GetContentInfoSubDir(ContentType type) { return openttd_rust_content_sub_dir(type); }

#endif /* NETWORK_CORE_TCP_CONTENT_TYPE_H */
