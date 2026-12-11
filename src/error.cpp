/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file error.cpp Reporting of errors. */

#include "stdafx.h"
#include "error_func.h"
#include "rust/services_assert.h"
#include "safeguards.h"

/** `NOT_REACHED` at a location given as its line and file. */
[[noreturn]] static void NotReachedAt(uint32_t line, std::string_view file)
{
	FatalError("NOT_REACHED triggered at line {} of {}", line, file);
}

[[noreturn]] void NOT_REACHED(const std::source_location location)
{
	NotReachedAt(location.line(), location.file_name());
}

/** The report of a failed assertion of `expression` at a location given as its line and file. */
[[noreturn]] static void AssertFailedAt(std::string_view expression, uint32_t line, std::string_view file)
{
	FatalError("Assertion failed at line {} of {}: {}", line, file, expression);
}

[[noreturn]] void AssertFailedError(std::string_view expression, const std::source_location location)
{
	AssertFailedAt(expression, location.line(), location.file_name());
}

/**
 * A failed Rust assertion of `expression` at `line` of `file`, under the policy this build gives `assert`:
 * the special handler with `NDEBUG` and `WITH_ASSERT`, nothing with `NDEBUG` alone, and the C library's
 * own assertion failure without `NDEBUG`, which keeps the runtime's dispatch and returns where it does.
 */
void RustAssertFailed([[maybe_unused]] const char *expression, [[maybe_unused]] size_t expression_length, [[maybe_unused]] const char *file, [[maybe_unused]] size_t file_length, [[maybe_unused]] uint32_t line) noexcept
{
#if defined(NDEBUG) && defined(WITH_ASSERT)
	AssertFailedAt({expression, expression_length}, line, {file, file_length});
#elif !defined(NDEBUG)
	const std::string text(expression, expression_length);
	const std::string path(file, file_length);
#	if defined(_WIN32)
	_wassert(std::wstring(text.begin(), text.end()).c_str(), std::wstring(path.begin(), path.end()).c_str(), line);
#	elif defined(__APPLE__)
	__assert_rtn(nullptr, path.c_str(), static_cast<int>(line), text.c_str());
#	elif defined(__GLIBC__) || defined(__linux__) || defined(__EMSCRIPTEN__)
	__assert_fail(text.c_str(), path.c_str(), line, nullptr);
#	else
	AssertFailedAt(text, line, path);
#	endif
#endif
}

/** `NOT_REACHED` at a Rust site, given as its file and line. */
void RustNotReached(const char *file, size_t file_length, uint32_t line) noexcept
{
	NotReachedAt(line, {file, file_length});
}

/** Bind the canonical native assertion policy before ordinary game/tool entries. */
static const bool _rust_assert_bound = (openttd_rust_assert_bind(RustAssertFailed, nullptr), true);
