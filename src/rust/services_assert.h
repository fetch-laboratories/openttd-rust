/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_assert.h Canonical native invariant-failure operation. */
#ifndef RUST_SERVICES_ASSERT_H
#define RUST_SERVICES_ASSERT_H
void RustAssertFailed(const char *expression, size_t expression_length, const char *file, size_t file_length, uint32_t line) noexcept;
[[noreturn]] void RustNotReached(const char *file, size_t file_length, uint32_t line) noexcept;
struct OpenTTDSharedServices;
extern "C" void openttd_rust_assert_bind(void (*failed)(const char *, size_t, const char *, size_t, uint32_t) noexcept, const OpenTTDSharedServices *shared);
#endif /* RUST_SERVICES_ASSERT_H */
