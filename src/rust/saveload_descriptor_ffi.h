/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file saveload_descriptor_ffi.h Scalar members of the save/load descriptors, laid out once in Rust (saveload/descriptor.rs). */

#ifndef RUST_SAVELOAD_DESCRIPTOR_FFI_H
#define RUST_SAVELOAD_DESCRIPTOR_FFI_H

#include <stddef.h>
#include <stdint.h>

enum SaveLoadType : uint8_t;
enum SaveLoadVersion : uint16_t;
enum VarTypes : uint16_t;
typedef uint32_t VarType;
typedef void *SaveLoadAddrProc(void *base, size_t extra);

/** The scalar members of #SaveLoad, which derives from this base and keeps the name and handler. */
struct OpenTTDSaveLoadDescriptor {
	SaveLoadType cmd;    ///< The action to take with the saved/loaded type, All types need different action.
	VarType conv;        ///< Type of the variable to be saved; this field combines both FileVarType and MemVarType.
	uint16_t length;       ///< (Conditional) length of the variable (eg. arrays) (max array size is 65536 elements).
	SaveLoadVersion version_from;   ///< Save/load the variable starting from this savegame version.
	SaveLoadVersion version_to;     ///< Save/load the variable before this savegame version.
	SaveLoadAddrProc *address_proc; ///< Callback proc the get the actual variable address in memory.
	size_t extra_data;              ///< Extra data for the callback proc.
};

/** The scalar members of #SaveLoadCompat, which derives from this base and keeps the name. */
struct OpenTTDSaveLoadCompatDescriptor {
	VarTypes null_type; ///< The type associated with the NULL field; defaults to SLE_FILE_U8 to just count bytes.
	uint16_t null_length; ///< Length of the NULL field.
	SaveLoadVersion version_from; ///< Save/load the variable starting from this savegame version.
	SaveLoadVersion version_to; ///< Save/load the variable before this savegame version.
};

#endif /* RUST_SAVELOAD_DESCRIPTOR_FFI_H */
