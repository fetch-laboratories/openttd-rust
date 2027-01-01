/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file json.hpp Exception type thrown by C++ callers of `json.rs` (`script/admin_conversion.cpp`, #1578). */
#ifndef RUST_JSON_HPP
#define RUST_JSON_HPP
#include <stdexcept>

/** An access that the type of a JSON value does not allow, or a string that is not UTF-8 in a dump. Nothing catches it. */
class JsonError : public std::runtime_error {
	using std::runtime_error::runtime_error;
};

#endif /* RUST_JSON_HPP */
