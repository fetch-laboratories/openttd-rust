/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file md5_type.h The type of an MD5 checksum, which Rust calculates (`md5.rs`). */
#ifndef MD5_TYPE_H
#define MD5_TYPE_H

/** The number of bytes in a MD5 hash. */
static const size_t MD5_HASH_BYTES = 16;

/** Container for storing a MD5 hash/checksum/digest. */
struct MD5Hash : std::array<uint8_t, MD5_HASH_BYTES> {
	MD5Hash() : std::array<uint8_t, MD5_HASH_BYTES>{} {}
};

#endif /* MD5_TYPE_H */
