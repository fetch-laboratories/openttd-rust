/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

 /** @file random_access_file_type.h Class related to random access to files. */

#ifndef RANDOM_ACCESS_FILE_TYPE_H
#define RANDOM_ACCESS_FILE_TYPE_H

#include "fileio_type.h"
#include "rust/random_access_file_ffi.h"

/**
 * A file from which bytes, words and double words are read in (potentially) a random order.
 *
 * This is mostly intended to be used for things that can be read from GRFs when needed, so
 * the graphics but also the sounds. This also ties into the spritecache as it uses these
 * files to load the sprites from when needed.
 */
class RandomAccessFile : protected OpenTTDRandomAccessFile {
public:
	RandomAccessFile(std::string_view filename, Subdirectory subdir);
	RandomAccessFile(const RandomAccessFile&) = delete;
	void operator=(const RandomAccessFile&) = delete;

	~RandomAccessFile() { openttd_rust_random_access_file_close(this); }

	/** Get the filename of the opened file with the path from the SubDirectory and the extension. */
	std::string_view GetFilename() const { return RustBytesView(this->filename); }
	/** Get the simplified filename of the opened file: its name without the SubDirectory or extension in lower case. */
	std::string_view GetSimplifiedFilename() const { return RustBytesView(this->simplified_filename); }

	size_t GetPos() const { return openttd_rust_random_access_file_get_pos(*this); }
	size_t GetStartPos() const { return this->start_pos; }
	size_t GetEndPos() const { return this->end_pos; }
	void SeekTo(size_t pos, int mode) { openttd_rust_random_access_file_seek_to(*this, pos, mode); }
	bool AtEndOfFile() const { return openttd_rust_random_access_file_at_end(*this) != 0; }

	uint8_t ReadByte() { return openttd_rust_random_access_file_read_byte(*this); }
	uint16_t ReadWord() { return openttd_rust_random_access_file_read_word(*this); }
	uint32_t ReadDword() { return openttd_rust_random_access_file_read_dword(*this); }

	void ReadBlock(void *ptr, size_t size) { openttd_rust_random_access_file_read_block(*this, static_cast<uint8_t *>(ptr), size); }
	void SkipBytes(size_t n) { openttd_rust_random_access_file_skip_bytes(*this, n); }
};

#endif /* RANDOM_ACCESS_FILE_TYPE_H */
