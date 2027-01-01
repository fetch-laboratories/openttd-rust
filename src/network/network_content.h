/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_content.h Part of the network protocol handling content distribution. */

#ifndef NETWORK_CONTENT_H
#define NETWORK_CONTENT_H

#include <algorithm>
#include <array>
#include <ranges>
#include <span>
#include "core/config.h"
#include "core/tcp_content_type.h"
#include "../newgrf_config.h"
#include "../rust/network_content_ffi.h"

/** Callbacks for notifying others about incoming data */
struct ContentCallback {
	/**
	 * Callback for when the connection has finished
	 * @param success whether the connection was made or that we failed to make it
	 */
	virtual void OnConnect([[maybe_unused]] bool success) {}

	/**
	 * Callback for when the connection got disconnected.
	 */
	virtual void OnDisconnect() {}

	/**
	 * We received a content info.
	 * @param ci the content info
	 */
	virtual void OnReceiveContentInfo([[maybe_unused]] const ContentInfo &ci) {}

	/**
	 * We have progress in the download of a file
	 * @param ci the content info of the file
	 * @param bytes the number of bytes downloaded since the previous call
	 */
	virtual void OnDownloadProgress([[maybe_unused]] const ContentInfo &ci, [[maybe_unused]] int bytes) {}

	/**
	 * We have finished downloading a file
	 * @param cid the ContentID of the downloaded file
	 */
	virtual void OnDownloadComplete([[maybe_unused]] ContentID cid) {}

	/** Silentium */
	virtual ~ContentCallback() = default;
};

/** The content client, whose state is Rust's (network_content.rs), for its windows. */
class ClientNetworkContentSocketHandler {
public:
	static void Connect() { openttd_rust_content_connect(); }
	static void CloseConnection() { openttd_rust_content_close(); }
	static void Cancel() { openttd_rust_content_cancel(); }

	static void RequestContentList(ContentType type) { openttd_rust_content_request_type(type); }
	static void RequestContentList(std::span<const ContentID> content_ids) { openttd_rust_content_request_ids(content_ids.data(), content_ids.size()); }

	/**
	 * Request the content list for a list of content infos.
	 * @param cv The infos, which may be \c nullptr. The client takes those that it does not know.
	 * @param send_md5sum Whether to send the checksums, too.
	 */
	static void RequestContentList(ContentVector *cv, bool send_md5sum = true)
	{
		if (cv == nullptr) return;

		/* The missing NewGRFs of a game are the longest list, and Rust asserts that there are fewer than 255. */
		std::array<ContentInfo *, NETWORK_MAX_GRF_COUNT> infos;
		const size_t count = std::min(cv->size(), infos.size());
		for (size_t i = 0; i < count; i++) infos[i] = (*cv)[i].get();
		openttd_rust_content_request_vector(infos.data(), count, send_md5sum);
		for (size_t i = 0; i < count; i++) {
			if (infos[i] == nullptr) static_cast<void>((*cv)[i].release());
		}
	}

	static void DownloadSelectedContent(uint &files, uint &bytes, bool fallback = false)
	{
		files = bytes = 0; // Rust takes references to them.
		openttd_rust_content_download(&files, &bytes, fallback);
	}

	static void Select(ContentID cid) { openttd_rust_content_select(cid); }
	static void Unselect(ContentID cid) { openttd_rust_content_unselect(cid); }
	static void SelectAll() { openttd_rust_content_select_all(); }
	static void SelectUpgrade() { openttd_rust_content_select_upgrade(); }
	static void UnselectAll() { openttd_rust_content_unselect_all(); }
	static void ToggleSelectedState(const ContentInfo &ci) { openttd_rust_content_toggle(&ci); }

	/** Appends the content that depends on \a child, directly or not, and \a child itself. */
	static void ReverseLookupTreeDependency(ConstContentVector &tree, const ContentInfo *child)
	{
		openttd_rust_content_tree(&tree, child, [](void *tree, const ContentInfo *ci) noexcept { static_cast<ConstContentVector *>(tree)->push_back(ci); });
	}

	/**
	 * Get a read-only view of content info for iterating externally.
	 * @return Read-only view of content info.
	 */
	static auto Info()
	{
		size_t count = 0;
		ContentInfo *const *infos = openttd_rust_content_infos(&count);
		return std::span(infos, count) | std::views::transform([](const ContentInfo *ci) -> const ContentInfo & { return *ci; });
	}

	static void Clear() { openttd_rust_content_clear(); }

	/** Add a callback to this class */
	static void AddCallback(ContentCallback *cb) { openttd_rust_content_add_callback(cb); }
	/** Remove a callback */
	static void RemoveCallback(ContentCallback *cb) { openttd_rust_content_remove_callback(cb); }
};

/** The client we use to connect to the server. */
inline constexpr ClientNetworkContentSocketHandler _network_content_client;

void ShowNetworkContentListWindow(ContentVector *cv = nullptr, ContentType type1 = CONTENT_TYPE_END, ContentType type2 = CONTENT_TYPE_END);

extern "C" void openttd_rust_show_missing_content_window(const GRFConfigList *list);
inline void ShowMissingContentWindow(const GRFConfigList &list) { openttd_rust_show_missing_content_window(&list); }

#endif /* NETWORK_CONTENT_H */
