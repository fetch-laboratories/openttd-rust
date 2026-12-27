/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file rust_vector.h A Rust-owned vector viewed in place by native readers. */
#ifndef RUST_RUST_VECTOR_H
#define RUST_RUST_VECTOR_H
#include <cstddef>
#include <iterator>
#include <span>
/** Rust allocates and frees the items; native tables build borrowed views with zero capacity. */
template <typename T>
struct RustVector {
	using value_type = T;
	const T *items;
	size_t count;
	size_t capacity;
	size_t size() const { return this->count; }
	bool empty() const { return this->count == 0; }
	const T *begin() const { return this->items; }
	const T *end() const { return this->items + this->count; }
	T *begin() { return const_cast<T *>(this->items); }
	T *end() { return const_cast<T *>(this->items) + this->count; }
	std::reverse_iterator<const T *> rbegin() const { return std::reverse_iterator<const T *>(this->end()); }
	std::reverse_iterator<const T *> rend() const { return std::reverse_iterator<const T *>(this->begin()); }
	T &front() { return const_cast<T &>(this->items[0]); }
	const T &front() const { return this->items[0]; }
	T &back() { return const_cast<T &>(this->items[this->count - 1]); }
	const T &back() const { return this->items[this->count - 1]; }
	T &operator[](size_t index) { return const_cast<T &>(this->items[index]); }
	const T &operator[](size_t index) const { return this->items[index]; }
	operator std::span<const T>() const { return {this->items, this->count}; }
};
#endif /* RUST_RUST_VECTOR_H */
