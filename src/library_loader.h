/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file library_loader.h Functions/types related to loading libraries dynamically. */

#ifndef LIBRARY_LOADER_H
#define LIBRARY_LOADER_H

#include "rust/string_services.h"
#include "rust/string_sink_ffi.h"

/* The loader of the system (library_loader.rs). Null means an error, whose text went to the sink. */
extern "C" {
void openttd_rust_close_library(void *handle);
void *openttd_rust_get_library_symbol(void *handle, OpenTTDByteSpan symbol_name, OpenTTDRustStringSink sink, void *target);
void *openttd_rust_open_library(OpenTTDByteSpan filename, OpenTTDRustStringSink sink, void *target);
}

/** A library for the C++ of Windows. */
class LibraryLoader {
public:
	/**
	 * A function loaded from a library.
	 *
	 * Will automatically cast to the correct function pointer type on retrieval.
	 */
	class Function {
	public:
		explicit Function(void *p) : p(p) {}

		template <typename T, typename = std::enable_if_t<std::is_function_v<T>>>
		operator T *() const
		{
			return reinterpret_cast<T *>(this->p);
		}

	private:
		void *p;
	};

	/**
	 * Load a library with the given filename.
	 */
	explicit LibraryLoader(const std::string &filename)
	{
		this->handle = this->OpenLibrary(filename);
	}

	/**
	 * Close the library.
	 */
	~LibraryLoader()
	{
		if (this->handle != nullptr) {
			this->CloseLibrary();
		}
	}

	/**
	 * Check whether an error occurred while loading the library or a function.
	 *
	 * @return Whether an error occurred.
	 */
	bool HasError()
	{
		return this->error.has_value();
	}

	/**
	 * Get the last error that occurred while loading the library or a function.
	 *
	 * @return The error message.
	 */
	std::string GetLastError()
	{
		return this->error.value_or("No error");
	}

	/**
	 * Get a function from a loaded library.
	 *
	 * @param symbol_name The name of the function to get.
	 * @return The function. Check HasError() before using.
	 */
	Function GetFunction(const std::string &symbol_name)
	{
		if (this->error.has_value()) return Function(nullptr);
		return Function(this->GetSymbol(symbol_name));
	}

private:
	/** Take the error of a call of Rust that returned null. */
	void *OrError(void *result, std::string &&message)
	{
		if (result == nullptr) this->error = std::move(message);
		return result;
	}

	/**
	 * Open the library with the given filename. Sets error if any error occurred.
	 * @param filename The filename of the library to open.
	 */
	void *OpenLibrary(const std::string &filename)
	{
		std::string message;
		void *library = openttd_rust_open_library(RustByteSpan(filename), RustStringAppend, &message);
		return this->OrError(library, std::move(message));
	}

	/** Close the library. */
	void CloseLibrary() { openttd_rust_close_library(this->handle); }

	/**
	 * Get a symbol from the library. Sets error if any error occurred.
	 * @param symbol_name The name of the symbol to get.
	 */
	void *GetSymbol(const std::string &symbol_name)
	{
		std::string message;
		void *symbol = openttd_rust_get_library_symbol(this->handle, RustByteSpan(symbol_name), RustStringAppend, &message);
		return this->OrError(symbol, std::move(message));
	}

	std::optional<std::string> error = {}; ///< The last error that occurred, if set.
	void *handle = nullptr; ///< Handle to the library.
};

#endif /* LIBRARY_LOADER_H */
