/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_content_ffi.h The content client's Rust entries (network_content.rs), for its C++ windows. */
#ifndef RUST_NETWORK_CONTENT_FFI_H
#define RUST_NETWORK_CONTENT_FFI_H
#include "../network/core/tcp_content_type.h"
#include <vector>
struct ContentCallback;
/** Vector with content info */
using ContentVector = std::vector<ContentInfoPtr>;
/** Vector with constant content info */
using ConstContentVector = std::vector<const ContentInfo *>;
/** The table of the windows' callbacks, generated from `network_content.rs`. */
struct OpenTTDContentServices;
const OpenTTDContentServices &GetRustContentServices() noexcept;
extern "C" {
void openttd_rust_content_add_callback(ContentCallback *) noexcept;
void openttd_rust_content_bind(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_cancel() noexcept;
void openttd_rust_content_clear() noexcept;
void openttd_rust_content_close() noexcept;
void openttd_rust_content_connect() noexcept;
void openttd_rust_content_download(uint32_t *, uint32_t *, bool) noexcept;
OpenTTDContentInfo *const *openttd_rust_content_infos(size_t *) noexcept;
void openttd_rust_content_remove_callback(ContentCallback *) noexcept;
void openttd_rust_content_request_ids(const ContentID *, size_t) noexcept;
void openttd_rust_content_request_type(uint8_t) noexcept;
/** Takes the records that the client does not know, and leaves null in their places. */
void openttd_rust_content_request_vector(OpenTTDContentInfo **infos, size_t count, bool send_md5sum) noexcept;
void openttd_rust_content_select(ContentID) noexcept;
void openttd_rust_content_select_all() noexcept;
void openttd_rust_content_select_upgrade() noexcept;
void openttd_rust_content_toggle(const OpenTTDContentInfo *) noexcept;
void openttd_rust_content_tree(void *tree, const OpenTTDContentInfo *child, void (*push)(void *tree, const OpenTTDContentInfo *) noexcept) noexcept;
void openttd_rust_content_unselect(ContentID) noexcept;
void openttd_rust_content_unselect_all() noexcept;
}
#endif /* RUST_NETWORK_CONTENT_FFI_H */
