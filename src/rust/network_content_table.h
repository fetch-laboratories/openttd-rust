/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_content_table.h The content client table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NETWORK_CONTENT_TABLE_H
#define RUST_NETWORK_CONTENT_TABLE_H
#include "network_content_ffi.h"

/* The native client is a process-wide shell. Leaves do not retain record pointers;
 * callbacks, socket closes and error windows may reenter the Rust entries. */
struct OpenTTDContentServices {
	void (*callback_complete)(ContentCallback *, ContentID) noexcept OPENTTD_SERVICE_DEFAULT(callback_complete);
	void (*callback_connect)(ContentCallback *, bool) noexcept OPENTTD_SERVICE_DEFAULT(callback_connect);
	void (*callback_disconnect)(ContentCallback *) noexcept OPENTTD_SERVICE_DEFAULT(callback_disconnect);
	void (*callback_progress)(ContentCallback *, const OpenTTDContentInfo *, int) noexcept OPENTTD_SERVICE_DEFAULT(callback_progress);
	void (*callback_receive)(ContentCallback *, const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(callback_receive);
	NetworkTCPSocketHandler *client;
	void (*close_socket)() noexcept OPENTTD_SERVICE_DEFAULT(close_socket);
	void (*connect)() noexcept OPENTTD_SERVICE_DEFAULT(connect);
	OpenTTDByteSpan (*content_version)() noexcept OPENTTD_SERVICE_DEFAULT(content_version);
	OpenTTDContentIdSpan (*dependencies)(const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(dependencies);
	void (*dependency_push)(OpenTTDContentInfo *, ContentID) noexcept OPENTTD_SERVICE_DEFAULT(dependency_push);
	void *(*description)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(description);
	bool (*extract)(const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(extract);
	void (*file_close)() noexcept OPENTTD_SERVICE_DEFAULT(file_close);
	bool (*file_create)(const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(file_create);
	bool (*file_open)() noexcept OPENTTD_SERVICE_DEFAULT(file_open);
	size_t (*file_write)(const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(file_write);
	void *(*filename)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(filename);
	OpenTTDHasContentProc *(*get_has_content_proc_for_content_type)(ContentType) noexcept OPENTTD_SERVICE_DEFAULT(get_has_content_proc_for_content_type);
	bool (*has_content_proc)(OpenTTDHasContentProc *, const OpenTTDContentInfo *, bool) noexcept OPENTTD_SERVICE_DEFAULT(has_content_proc);
	void (*http_get)(OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(http_get);
	void (*http_mirror)(OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(http_mirror);
	void (*info_assign)(OpenTTDContentInfo *, const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(info_assign);
	void (*info_delete)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(info_delete);
	OpenTTDContentInfo *(*info_new)() noexcept OPENTTD_SERVICE_DEFAULT(info_new);
	OpenTTDContentInfo *(*list_get)(ContentVector *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(list_get);
	OpenTTDContentInfo *(*list_release)(ContentVector *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(list_release);
	size_t (*list_size)(const ContentVector *) noexcept OPENTTD_SERVICE_DEFAULT(list_size);
	void *(*name)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(name);
	void (*queue_reset)() noexcept OPENTTD_SERVICE_DEFAULT(queue_reset);
	void (*string_assign)(void *, const void *) noexcept OPENTTD_SERVICE_DEFAULT(string_assign);
	bool (*string_empty)(const void *) noexcept OPENTTD_SERVICE_DEFAULT(string_empty);
	void *(*tag)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(tag);
	const OpenTTDNetworkTcpServices *tcp;
	void (*tcp_close)() noexcept OPENTTD_SERVICE_DEFAULT(tcp_close);
	void (*tree_push)(ConstContentVector *, const OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(tree_push);
	void *(*url)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(url);
	void *(*version)(OpenTTDContentInfo *) noexcept OPENTTD_SERVICE_DEFAULT(version);
};
#endif /* RUST_NETWORK_CONTENT_TABLE_H */
