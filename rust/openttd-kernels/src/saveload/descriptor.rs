/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SaveLoad` and `SaveLoadCompat` from `saveload.h`: the scalar members of each descriptor,
//! which the native structs derive from, and the walk over a `SaveLoadTable`.
//!
//! A table is a native array of `SaveLoad` (or `SaveLoadCompat`) whose base sits at offset 0
//! of each element; the native code publishes the element stride and the offset of `name`.
//! The tables are static descriptor arrays or load descriptions that no codec operation
//! changes while it walks them, as in the original. Each member is a field-sized load where
//! its caller uses it, so no borrow of native memory outlives the load.

use super::{
    OpenTTDSaveLoadServices, SaveLoadType, SaveLoadVersion, VarType, VarTypes, mem_type, version,
};
use crate::services_assert::native_assert;
use std::ffi::c_void;

/// `SaveLoadAddrProc`: the callback that returns the address of a variable in `base`.
pub type SaveLoadAddrProc = extern "C" fn(base: *mut c_void, extra: usize) -> *mut c_void;

/// The scalar members of `SaveLoad`, the save/load descriptor of one field.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Descriptor {
    /// The action to take with the saved/loaded type, All types need different action.
    pub cmd: SaveLoadType,
    /// Type of the variable to be saved; this field combines both `FileVarType` and
    /// `MemVarType`.
    pub conv: VarType,
    /// (Conditional) length of the variable (eg. arrays) (max array size is 65536 elements).
    pub length: u16,
    /// Save/load the variable starting from this savegame version.
    pub version_from: SaveLoadVersion,
    /// Save/load the variable before this savegame version.
    pub version_to: SaveLoadVersion,
    /// Callback proc the get the actual variable address in memory; null for a null-variable.
    pub address_proc: Option<SaveLoadAddrProc>,
    /// Extra data for the callback proc.
    pub extra_data: usize,
}

/// The scalar members of `SaveLoadCompat`: `SaveLoad` information for backwards
/// compatibility.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CompatDescriptor {
    /// The type associated with the NULL field; defaults to `SLE_FILE_U8` to just count bytes.
    pub null_type: VarTypes,
    /// Length of the NULL field.
    pub null_length: u16,
    /// Save/load the variable starting from this savegame version.
    pub version_from: SaveLoadVersion,
    /// Save/load the variable before this savegame version.
    pub version_to: SaveLoadVersion,
}

/// A `SaveLoadTable`: the span of a native `SaveLoad` array.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Table {
    pub data: *const Descriptor,
    pub count: usize,
}

/// A `SaveLoadCompatTable`: the span of a native `SaveLoadCompat` array.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CompatTable {
    pub data: *const CompatDescriptor,
    pub count: usize,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSaveLoadCompatDescriptor" ["probe"] => CompatDescriptor {
        null_type,
        null_length,
        version_from,
        version_to,
    };
    "OpenTTDSaveLoadCompatTable" ["probe"] => CompatTable { data, count };
    "OpenTTDSaveLoadDescriptor" ["probe"] => Descriptor {
        cmd,
        conv,
        length,
        version_from,
        version_to,
        address_proc,
        extra_data,
    };
    "OpenTTDSaveLoadTable" ["probe"] => Table { data, count };
}

impl Table {
    /// The elements of the table in order.
    pub(super) fn entries(self, services: &OpenTTDSaveLoadServices) -> impl Iterator<Item = Sld> {
        let stride = services.descriptor_stride;
        (0..self.count).map(move |i| Sld(self.data.wrapping_byte_add(i * stride)))
    }
}

impl CompatTable {
    /// The elements of the table in order.
    pub(super) fn entries(self, services: &OpenTTDSaveLoadServices) -> impl Iterator<Item = Slc> {
        let stride = services.compat_stride;
        (0..self.count).map(move |i| Slc(self.data.wrapping_byte_add(i * stride)))
    }
}

/// A `SaveLoad` element of a live table, whose members are loaded where they are used.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(super) struct Sld(pub(super) *const Descriptor);

#[allow(
    unsafe_code,
    reason = "field-sized loads of a native descriptor in place"
)]
impl Sld {
    /// `sld.cmd`.
    pub(super) fn cmd(self) -> SaveLoadType {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).cmd).read() }
    }

    /// `sld.conv`.
    pub(super) fn conv(self) -> VarType {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).conv).read() }
    }

    /// `sld.length`.
    pub(super) fn length(self) -> u16 {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).length).read() }
    }

    /// `sld.version_from`.
    fn version_from(self) -> SaveLoadVersion {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).version_from).read() }
    }

    /// `sld.version_to`.
    fn version_to(self) -> SaveLoadVersion {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).version_to).read() }
    }

    /// `sld.address_proc`.
    fn address_proc(self) -> Option<SaveLoadAddrProc> {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).address_proc).read() }
    }

    /// `sld.extra_data`.
    fn extra_data(self) -> usize {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).extra_data).read() }
    }
}

impl Sld {
    /// The `std::string name` of the descriptor.
    pub(super) fn name(self, services: &OpenTTDSaveLoadServices) -> *mut c_void {
        self.0
            .wrapping_byte_add(services.descriptor_name)
            .cast::<c_void>()
            .cast_mut()
    }
}

/// A `SaveLoadCompat` element of a live table, whose members are loaded where they are
/// used.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(super) struct Slc(*const CompatDescriptor);

#[allow(
    unsafe_code,
    reason = "field-sized loads of a native compat descriptor in place"
)]
impl Slc {
    /// `slc.null_type`.
    pub(super) fn null_type(self) -> VarTypes {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).null_type).read() }
    }

    /// `slc.null_length`.
    pub(super) fn null_length(self) -> u16 {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).null_length).read() }
    }

    /// `slc.version_from`.
    pub(super) fn version_from(self) -> SaveLoadVersion {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).version_from).read() }
    }

    /// `slc.version_to`.
    pub(super) fn version_to(self) -> SaveLoadVersion {
        // SAFETY: An element of a live table (module documentation).
        unsafe { (&raw const (*self.0).version_to).read() }
    }
}

impl Slc {
    /// The `std::string name` of the compat descriptor.
    pub(super) fn name(self, services: &OpenTTDSaveLoadServices) -> *mut c_void {
        self.0
            .wrapping_byte_add(services.compat_name)
            .cast::<c_void>()
            .cast_mut()
    }
}

/// `SlIsObjectValidInSavegame`: are we going to save this object or not?
pub(super) fn is_object_valid_in_savegame(sld: Sld) -> bool {
    version() >= sld.version_from() && version() < sld.version_to()
}

/// `GetVariableAddress`: get the address of the variable. Null-variables don't have an
/// address, everything else has a callback function that returns the address based on the
/// saveload data and the current object for non-globals.
pub(super) fn variable_address(object: *mut c_void, sld: Sld) -> *mut c_void {
    // Entry is a null-variable, mostly used to read old savegames etc.
    if mem_type(sld.conv()) == VarTypes::SLE_VAR_NULL {
        native_assert!(sld.address_proc().is_none());
        return std::ptr::null_mut();
    }

    // Everything else should be a non-null pointer.
    native_assert!(sld.address_proc().is_some());
    // Without the assertion the original calls through the null pointer and faults; the null
    // address faults at its first use instead.
    sld.address_proc()
        .map_or(std::ptr::null_mut(), |address_proc| {
            address_proc(object, sld.extra_data())
        })
}

/// `GetSavegameFileType`: return the type as saved/loaded inside the savegame.
pub(super) fn savegame_file_type(services: &OpenTTDSaveLoadServices, sld: Sld) -> u8 {
    let file = |t: VarTypes| t.0 as u8;
    match sld.cmd() {
        SaveLoadType::SL_VAR => super::file_type(sld.conv()).0 as u8,

        SaveLoadType::SL_STDSTR
        | SaveLoadType::SL_ARR
        | SaveLoadType::SL_VECTOR
        | SaveLoadType::SL_DEQUE => {
            (super::file_type(sld.conv()).0 | VarTypes::SLE_FILE_HAS_LENGTH_FIELD.0) as u8
        }

        SaveLoadType::SL_REF => file(reference_file_type()),

        SaveLoadType::SL_REFLIST | SaveLoadType::SL_REFVECTOR => {
            file(reference_file_type().or(VarTypes::SLE_FILE_HAS_LENGTH_FIELD))
        }

        SaveLoadType::SL_SAVEBYTE => file(VarTypes::SLE_FILE_U8),

        SaveLoadType::SL_STRUCT | SaveLoadType::SL_STRUCTLIST => {
            file(VarTypes::SLE_FILE_STRUCT.or(VarTypes::SLE_FILE_HAS_LENGTH_FIELD))
        }

        _ => super::not_reached(services),
    }
}

/// The file type of a reference: `SLE_FILE_U16` before `SLV_69`, then `SLE_FILE_U32`.
fn reference_file_type() -> VarTypes {
    if super::version_before(SaveLoadVersion::SLV_69) {
        VarTypes::SLE_FILE_U16
    } else {
        VarTypes::SLE_FILE_U32
    }
}
