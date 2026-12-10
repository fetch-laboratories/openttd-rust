/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_content_ffi.h Content client leaves and Rust entries. */
#ifndef RUST_NETWORK_CONTENT_FFI_H
#define RUST_NETWORK_CONTENT_FFI_H
#include "network_tcp_ffi.h"
#include "../network/core/tcp_content_type.h"
#include <memory>
#include <vector>
struct ContentCallback;
/** Vector with content info */
using ContentVector = std::vector<std::unique_ptr<ContentInfo>>;
/** Vector with constant content info */
using ConstContentVector = std::vector<const ContentInfo *>;
/** A native HasContentProc, opaque to Rust. */
struct OpenTTDHasContentProc;
struct OpenTTDContentIdSpan {
	const ContentID *data;
	size_t size;
};
/** The content client table, defined in network_content_table.h. */
struct OpenTTDContentServices;
const OpenTTDContentServices &GetRustContentServices() noexcept;
extern "C" {
void openttd_rust_content_add_callback(ContentCallback *) noexcept;
void openttd_rust_content_cancel(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_clear(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_close(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_connect(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_connected(const OpenTTDContentServices *, bool) noexcept;
void openttd_rust_content_download(const OpenTTDContentServices *, uint32_t *, uint32_t *, bool) noexcept;
uint8_t openttd_rust_content_http_cancelled() noexcept;
void openttd_rust_content_http_data(const OpenTTDContentServices *, const uint8_t *, size_t) noexcept;
void openttd_rust_content_http_failure(const OpenTTDContentServices *) noexcept;
OpenTTDContentInfo *const *openttd_rust_content_infos(size_t *) noexcept;
void openttd_rust_content_init(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_remove_callback(ContentCallback *) noexcept;
void openttd_rust_content_request_ids(const OpenTTDContentServices *, const ContentID *, size_t) noexcept;
void openttd_rust_content_request_queued(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_request_type(const OpenTTDContentServices *, ContentType) noexcept;
void openttd_rust_content_request_vector(const OpenTTDContentServices *, ContentVector *, bool) noexcept;
void openttd_rust_content_select(const OpenTTDContentServices *, ContentID) noexcept;
void openttd_rust_content_select_all(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_select_upgrade(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_send_receive(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_toggle(const OpenTTDContentServices *, const OpenTTDContentInfo *) noexcept;
void openttd_rust_content_tree(const OpenTTDContentServices *, ConstContentVector *, const OpenTTDContentInfo *) noexcept;
void openttd_rust_content_unselect(const OpenTTDContentServices *, ContentID) noexcept;
void openttd_rust_content_unselect_all() noexcept;
}
#endif /* RUST_NETWORK_CONTENT_FFI_H */
