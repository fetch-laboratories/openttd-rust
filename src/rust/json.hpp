/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file json.hpp Handles to the JSON values that Rust owns (json.rs), for the code that still fills them from C++. */
#ifndef RUST_JSON_HPP
#define RUST_JSON_HPP
#include "byte_span_ffi.h"
#include "call_ffi.h"

/** A JSON value. */
struct OpenTTDRustJson;

/* Every pointer is to a live value that nothing else accesses during the call, and every span is
 * readable for the call. json.rs says what each entry returns when the value has the wrong type. */
extern "C" {
OpenTTDRustJson *OPENTTD_RUST_CALL openttd_rust_json_create();
void OPENTTD_RUST_CALL openttd_rust_json_destroy(OpenTTDRustJson *root);
OpenTTDRustJson *OPENTTD_RUST_CALL openttd_rust_json_member(OpenTTDRustJson *value, OpenTTDByteSpan key);
const OpenTTDRustJson *OPENTTD_RUST_CALL openttd_rust_json_find(const OpenTTDRustJson *value, OpenTTDByteSpan key);
OpenTTDRustJson *OPENTTD_RUST_CALL openttd_rust_json_append(OpenTTDRustJson *value);
size_t OPENTTD_RUST_CALL openttd_rust_json_size(const OpenTTDRustJson *value);
const OpenTTDRustJson *OPENTTD_RUST_CALL openttd_rust_json_element(const OpenTTDRustJson *value, size_t index);
void OPENTTD_RUST_CALL openttd_rust_json_set_array(OpenTTDRustJson *value);
void OPENTTD_RUST_CALL openttd_rust_json_set_boolean(OpenTTDRustJson *value, bool boolean);
void OPENTTD_RUST_CALL openttd_rust_json_set_integer(OpenTTDRustJson *value, int64_t integer);
void OPENTTD_RUST_CALL openttd_rust_json_set_unsigned(OpenTTDRustJson *value, uint64_t integer);
void OPENTTD_RUST_CALL openttd_rust_json_set_string(OpenTTDRustJson *value, OpenTTDByteSpan string);
OpenTTDByteSpan OPENTTD_RUST_CALL openttd_rust_json_string(const OpenTTDRustJson *value);
OpenTTDByteSpan OPENTTD_RUST_CALL openttd_rust_json_type_name(const OpenTTDRustJson *value);
uint8_t OPENTTD_RUST_CALL openttd_rust_json_dump(const OpenTTDRustJson *value, int32_t indent, void (OPENTTD_RUST_CALL *sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
}

/** An access that the type of a JSON value does not allow, or a string that is not UTF-8 in a dump. Nothing catches it. */
class JsonError : public std::runtime_error {
	using std::runtime_error::runtime_error;
};

inline OpenTTDByteSpan RustJsonSpan(std::string_view text)
{
	return {reinterpret_cast<const uint8_t *>(text.data()), text.size()};
}

inline std::string_view RustJsonText(OpenTTDByteSpan span)
{
	return {reinterpret_cast<const char *>(span.data), span.size};
}

/** The sink of the entries that write a text: append to the std::string \a target. */
inline void OPENTTD_RUST_CALL RustJsonSink(void *target, const uint8_t *bytes, size_t length) noexcept
{
	static_cast<std::string *>(target)->append(reinterpret_cast<const char *>(bytes), length);
}

/** Throw an error whose \a message ends with the type of \a value. */
[[noreturn]] inline void ThrowJsonTypeError(const OpenTTDRustJson *value, std::string message)
{
	message += RustJsonText(openttd_rust_json_type_name(value));
	throw JsonError(message);
}

/** A JSON value to read. */
class JsonView {
	const OpenTTDRustJson *value;

public:
	explicit JsonView(const OpenTTDRustJson *value) : value(value) {}

	/** The member \a key of an object that has it. */
	JsonView operator[](std::string_view key) const
	{
		const OpenTTDRustJson *member = openttd_rust_json_find(this->value, RustJsonSpan(key));
		if (member == nullptr && RustJsonText(openttd_rust_json_type_name(this->value)) != "object") ThrowJsonTypeError(this->value, "[json.exception.type_error.305] cannot use operator[] with a string argument with ");
		assert(member != nullptr);
		return JsonView{member};
	}

	/** How many values a loop over this one visits: the elements of an array, none for null, or the value itself. */
	size_t size() const { return openttd_rust_json_size(this->value); }

	/** The value that such a loop visits at \a index. */
	JsonView At(size_t index) const { return JsonView{openttd_rust_json_element(this->value, index)}; }

	/** The text of a string. */
	std::string GetString() const
	{
		OpenTTDByteSpan string = openttd_rust_json_string(this->value);
		if (string.data == nullptr) ThrowJsonTypeError(this->value, "[json.exception.type_error.302] type must be string, but is ");
		return std::string{RustJsonText(string)};
	}
};

/**
 * A reference to a JSON value to fill. It stays valid while the value's object gains members, but
 * not while its array gains elements.
 */
class JsonRef {
protected:
	OpenTTDRustJson *value;

public:
	explicit JsonRef(OpenTTDRustJson *value) : value(value) {}
	JsonRef(const JsonRef &) = default;
	JsonRef &operator=(const JsonRef &) = delete;

	/** The value itself, for the entries of Rust that fill it. */
	OpenTTDRustJson *Get() const { return this->value; }

	/** The member \a key, made if it is absent; a null value becomes an object. */
	JsonRef operator[](std::string_view key) const
	{
		OpenTTDRustJson *member = openttd_rust_json_member(this->value, RustJsonSpan(key));
		if (member == nullptr) ThrowJsonTypeError(this->value, "[json.exception.type_error.305] cannot use operator[] with a string argument with ");
		return JsonRef{member};
	}

	/** Append null and return it; a null value becomes an array. */
	JsonRef Append() const
	{
		OpenTTDRustJson *element = openttd_rust_json_append(this->value);
		if (element == nullptr) ThrowJsonTypeError(this->value, "[json.exception.type_error.308] cannot use push_back() with ");
		return JsonRef{element};
	}

	/** Make this an empty array. */
	void SetArray() const { openttd_rust_json_set_array(this->value); }

	void operator=(std::string_view string) const { openttd_rust_json_set_string(this->value, RustJsonSpan(string)); }
	void operator=(const std::string &string) const { *this = std::string_view{string}; }
	void operator=(const char *string) const { *this = std::string_view{string}; }

	template <std::integral T>
	void operator=(T number) const
	{
		if constexpr (std::is_same_v<T, bool>) {
			openttd_rust_json_set_boolean(this->value, number);
		} else if constexpr (std::is_signed_v<T>) {
			openttd_rust_json_set_integer(this->value, number);
		} else {
			openttd_rust_json_set_unsigned(this->value, number);
		}
	}

	void operator=(std::span<const uint32_t> numbers) const
	{
		this->SetArray();
		for (uint32_t number : numbers) this->Append() = number;
	}
};

/** The root of a JSON value, which it owns: null at first. */
class Json : public JsonRef {
public:
	Json() : JsonRef(openttd_rust_json_create()) {}
	Json(const Json &) = delete;
	Json &operator=(const Json &) = delete;
	~Json() { openttd_rust_json_destroy(this->value); }

	/** The value to read. */
	JsonView View() const { return JsonView{this->value}; }

	/**
	 * The value's text.
	 * @param indent The spaces of each level, or -1 for a text of one line.
	 */
	std::string Dump(int indent) const
	{
		std::string text;
		if (openttd_rust_json_dump(this->value, indent, RustJsonSink, &text) == 0) throw JsonError(text);
		return text;
	}
};

#endif /* RUST_JSON_HPP */
