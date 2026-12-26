/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SaveLoad`, `SaveLoadCompat` and `SaveLoadHandler` from `saveload.h`: the tables that
//! describe the saved fields of each chunk, and the rules the codec reads them by.
//!
//! A table is a static array, or a load description that a header read returned. No codec
//! operation changes a table while it walks it, as in the original.

#![deny(unsafe_code)]
use super::{
    OpenTTDSaveLoadServices, SaveLoadType, SaveLoadVersion, Status, VarType, VarTypes, mem_type,
    version,
};
use crate::game_state::GameState;
use crate::services_assert::native_assert;
use std::ffi::c_void;

/// `SaveLoadAddrProc`: the callback that returns the address of a variable in `base`.
pub type SaveLoadAddrProc = extern "C" fn(base: *mut c_void, extra: usize) -> *mut c_void;

/// `SlIsObjectValidInSavegame`: are we going to save this object or not?
pub(super) fn is_object_valid_in_savegame(sld: &SaveLoad) -> bool {
    version() >= sld.version_from && version() < sld.version_to
}

/// `GetVariableAddress`: get the address of the variable. Null-variables don't have an
/// address, everything else has a callback function that returns the address based on the
/// saveload data and the current object for non-globals.
pub(super) fn variable_address(object: *mut c_void, sld: &SaveLoad) -> *mut c_void {
    // Entry is a null-variable, mostly used to read old savegames etc.
    if mem_type(sld.conv) == VarTypes::SLE_VAR_NULL {
        native_assert!(sld.address_proc.is_none());
        return std::ptr::null_mut();
    }

    // Everything else should be a non-null pointer.
    native_assert!(sld.address_proc.is_some());
    // Without the assertion the original calls through the null pointer and faults; the null
    // address faults at its first use instead.
    sld.address_proc
        .map_or(std::ptr::null_mut(), |address_proc| {
            address_proc(object, sld.extra_data)
        })
}

/// `GetSavegameFileType`: return the type as saved/loaded inside the savegame.
pub(super) fn savegame_file_type(services: &OpenTTDSaveLoadServices, sld: &SaveLoad) -> u8 {
    let file = |t: VarTypes| t.0 as u8;
    match sld.cmd {
        SaveLoadType::SL_VAR => super::file_type(sld.conv).0 as u8,

        SaveLoadType::SL_STDSTR
        | SaveLoadType::SL_RUSTSTR
        | SaveLoadType::SL_ARR
        | SaveLoadType::SL_VECTOR
        | SaveLoadType::SL_DEQUE => {
            (super::file_type(sld.conv).0 | VarTypes::SLE_FILE_HAS_LENGTH_FIELD.0) as u8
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

/// `SaveLoadAddrProc` of a member: the address `extra` bytes into `base`.
pub(crate) extern "C" fn member_address(base: *mut c_void, extra: usize) -> *mut c_void {
    base.wrapping_byte_add(extra)
}

/// `SaveLoadAddrProc` of a global: the address `extra`, whatever the object.
extern "C" fn global_address(_base: *mut c_void, extra: usize) -> *mut c_void {
    std::ptr::with_exposed_provenance_mut(extra)
}

/// `std::shared_ptr<SaveLoadHandler>`: the handler of a `SaveLoad`.
#[derive(Clone)]
pub(crate) enum Handler {
    /// No handler: the entry is not a struct.
    None,
    /// `SlSkipHandler`, which the header assigns to a struct the file declares and the code
    /// does not know.
    Skip(std::sync::Arc<SkipHandler>),
    /// The handler of a struct the code knows, shared by every copy of its table's entry as the
    /// original's tables share one handler instance.
    Rust(&'static dyn StructHandler),
}

/// A `SaveLoadHandler`: its virtuals over the object of the struct member's
/// table, and the load description the last header read assigned it.
///
/// Each virtual reenters the codec through `SlObject` over the handler's own tables, and
/// borrows nothing of the codec across it.
pub(crate) trait StructHandler: Sync {
    /// `Save`: save the object to disk.
    fn save(&self, _services: &OpenTTDSaveLoadServices, _object: *mut c_void) -> Status {
        Ok(())
    }

    /// `Load`: load the object from disk.
    fn load(&self, _services: &OpenTTDSaveLoadServices, _object: *mut c_void) -> Status {
        Ok(())
    }

    /// `LoadCheck`: similar to load, but used only to validate savegames.
    fn load_check(&self, _services: &OpenTTDSaveLoadServices, _object: *mut c_void) -> Status {
        Ok(())
    }

    /// `FixPointers`: a post-load callback to fix `SL_REF` integers into pointers.
    fn fix_pointers(&self, _services: &OpenTTDSaveLoadServices, _object: *mut c_void) -> Status {
        Ok(())
    }

    /// `GetDescription`: get the description of the fields in the savegame.
    fn description(&self) -> &'static [SaveLoad];

    /// `GetCompatDescription`: get the pre-header description of the fields in the savegame.
    fn compat_description(&self) -> &'static [SaveLoadCompat];

    /// `load_description`, which each header read assigns.
    fn load_description(&self) -> &LoadDescription;
}

/// The three methods of a [`StructHandler`] that name its tables: its description, its
/// pre-header description and the [`LoadDescription`] that is its first member.
macro_rules! tables {
    ($description:expr, $compat:expr) => {
        fn description(&self) -> &'static [$crate::saveload::descriptor::SaveLoad] {
            $description
        }

        fn compat_description(&self) -> &'static [$crate::saveload::descriptor::SaveLoadCompat] {
            $compat
        }

        fn load_description(&self) -> &$crate::saveload::descriptor::LoadDescription {
            &self.0
        }
    };
}
pub(super) use tables;

/// `SaveLoadHandler::load_description`: the description a table header last built for the
/// handler's struct, replaced by each header read that completes, so that each load uses
/// its own file's fields and field order. It is process-wide, as the handler is.
pub(crate) struct LoadDescription(GameState<Option<Vec<SaveLoad>>>);

impl LoadDescription {
    /// No description yet.
    pub(crate) const fn new() -> Self {
        Self(GameState::new(None))
    }

    /// `load_description = saveloads`.
    #[expect(
        unsafe_code,
        reason = "the codec's serialized thread replaces the process-wide slot"
    )]
    pub(super) fn set(&self, saveloads: Vec<SaveLoad>) {
        // SAFETY: The codec runs on one serialized thread, and no view of the old
        // description outlives the header read that replaces it.
        unsafe { *self.0.get() = Some(saveloads) };
    }

    /// `GetLoadDescription()`: the stored description, which it asserts is present.
    #[expect(
        unsafe_code,
        reason = "the codec's serialized thread reads the process-wide slot"
    )]
    pub(super) fn get(&self) -> &[SaveLoad] {
        // SAFETY: As `set`: the description is replaced only by a later header read, never
        // while a load walks it.
        let description = unsafe { &*self.0.get() };
        native_assert!(description.is_some());
        description.as_deref().unwrap_or(&[])
    }
}

/// `SlSkipHandler`: its `load_description`, assigned once when the header has read the
/// struct's own header.
pub(crate) struct SkipHandler {
    pub(super) load_description: std::sync::OnceLock<Vec<SaveLoad>>,
}

/// `SaveLoad`: the description of one field. Its address names memory Rust reaches without
/// a service, or a scalar global C++ still stores, from an address record the handler
/// fetches once per entry. An `SL_VECTOR` address names a `Vec`, of `Vec<u8>`s for strings,
/// and an `SL_STDSTR` address a `Vec<u8>`.
#[derive(Clone)]
pub(crate) struct SaveLoad {
    /// Name of this field (optional, used for tables).
    pub(super) name: std::borrow::Cow<'static, [u8]>,
    /// The action to take with the saved/loaded type, All types need different action.
    pub(super) cmd: SaveLoadType,
    /// Type of the variable to be saved; this field combines both `FileVarType` and
    /// `MemVarType`.
    pub(super) conv: VarType,
    /// (Conditional) length of the variable (eg. arrays) (max array size is 65536 elements).
    pub(super) length: u16,
    /// Save/load the variable starting from this savegame version.
    version_from: SaveLoadVersion,
    /// Save/load the variable before this savegame version.
    version_to: SaveLoadVersion,
    /// Callback proc the get the actual variable address in memory; none for a null-variable.
    pub(super) address_proc: Option<SaveLoadAddrProc>,
    /// Extra data for the callback proc.
    extra_data: usize,
    /// Custom handler for Save/Load procs.
    pub(super) handler: Handler,
}

/// `SaveLoadCompat`: `SaveLoad` information for backwards compatibility. An empty name marks
/// a null field.
pub(crate) struct SaveLoadCompat {
    /// Name of the field.
    pub(super) name: &'static [u8],
    /// The type associated with the NULL field; defaults to `SLE_FILE_U8` to just count bytes.
    pub(super) null_type: VarTypes,
    /// Length of the NULL field.
    pub(super) null_length: u16,
    /// Save/load the variable starting from this savegame version.
    pub(super) version_from: SaveLoadVersion,
    /// Save/load the variable before this savegame version.
    pub(super) version_to: SaveLoadVersion,
}

/// `SLE_GENERAL_NAME` of a member at `offset` of its object, between `from` and `to`.
const fn entry(
    name: &'static [u8],
    cmd: SaveLoadType,
    offset: usize,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    SaveLoad {
        cmd,
        conv: conv.0 as VarType,
        length: 0,
        version_from: from,
        version_to: to,
        address_proc: Some(member_address),
        extra_data: offset,
        name: std::borrow::Cow::Borrowed(name),
        handler: Handler::None,
    }
}

/// `SLE_CONDVAR`: a variable at `offset` of its object, saved between `from` and `to`.
pub(crate) const fn sle_condvar(
    name: &'static [u8],
    offset: usize,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(name, SaveLoadType::SL_VAR, offset, conv, from, to)
}

/// `SLE_VAR`: a variable at `offset` of its object, saved in every version.
pub(crate) const fn sle_var(name: &'static [u8], offset: usize, conv: VarTypes) -> SaveLoad {
    sle_condvar(
        name,
        offset,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_VECTOR`: a `Vec` at `offset` of its object, of elements of the memory type of
/// `conv`.
pub(crate) const fn sle_vector(name: &'static [u8], offset: usize, conv: VarTypes) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_VECTOR,
        offset,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_CONDARR`: an array of `length` elements at `offset` of its object, saved between
/// `from` and `to`.
pub(crate) const fn sle_condarr(
    name: &'static [u8],
    offset: usize,
    conv: VarTypes,
    length: u16,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = entry(name, SaveLoadType::SL_ARR, offset, conv, from, to);
    sld.length = length;
    sld
}

/// `SLE_ARR`: an array of `length` elements at `offset` of its object, saved in every
/// version.
pub(crate) const fn sle_arr(
    name: &'static [u8],
    offset: usize,
    conv: VarTypes,
    length: u16,
) -> SaveLoad {
    let mut sld = entry(
        name,
        SaveLoadType::SL_ARR,
        offset,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    );
    sld.length = length;
    sld
}

/// `SLEG_CONDVAR`: the global variable at `address`, saved between `from` and `to`.
pub(crate) fn sleg_condvar(
    name: &'static [u8],
    address: *mut c_void,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = entry(
        name,
        SaveLoadType::SL_VAR,
        address.expose_provenance(),
        conv,
        from,
        to,
    );
    sld.address_proc = Some(global_address);
    sld
}

/// `SLEG_VAR`: the global variable at `address`, saved in every version.
pub(crate) fn sleg_var(name: &'static [u8], address: *mut c_void, conv: VarTypes) -> SaveLoad {
    sleg_condvar(
        name,
        address,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLEG_CONDARR`: the global array of `length` elements at `address`, saved between `from` and
/// `to`.
pub(crate) fn sleg_condarr(
    name: &'static [u8],
    address: *mut c_void,
    conv: VarTypes,
    length: u16,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = sleg_condvar(name, address, conv, from, to);
    sld.cmd = SaveLoadType::SL_ARR;
    sld.length = length;
    sld
}

/// `SLEG_ARR`: the global array of `length` elements at `address`, saved in every version.
pub(crate) fn sleg_arr(
    name: &'static [u8],
    address: *mut c_void,
    conv: VarTypes,
    length: u16,
) -> SaveLoad {
    sleg_condarr(
        name,
        address,
        conv,
        length,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLEG_CONDVECTOR`: the global `Vec` at `address`, of elements of the memory type of `conv`,
/// saved between `from` and `to`.
pub(crate) fn sleg_condvector(
    name: &'static [u8],
    address: *mut c_void,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = sleg_condvar(name, address, conv, from, to);
    sld.cmd = SaveLoadType::SL_VECTOR;
    sld
}

/// `SLEG_SSTR`: the global string at `address`, a `Vec<u8>`, saved in every version.
pub(crate) fn sleg_sstr(name: &'static [u8], address: *mut Vec<u8>, conv: VarTypes) -> SaveLoad {
    sleg_condsstr(
        name,
        address,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLEG_CONDSSTR`: the global string at `address`, a `Vec<u8>`, saved between `from` and
/// `to`.
pub(crate) fn sleg_condsstr(
    name: &'static [u8],
    address: *mut Vec<u8>,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = sleg_condvar(name, address.cast(), conv, from, to);
    sld.cmd = SaveLoadType::SL_STDSTR;
    sld
}

/// `SLEG_CONDSTRUCTLIST`: a list of structs that `handler` saves and loads, saved between
/// `from` and `to`.
pub(crate) const fn sleg_condstructlist(
    name: &'static [u8],
    handler: &'static dyn StructHandler,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    SaveLoad {
        cmd: SaveLoadType::SL_STRUCTLIST,
        conv: 0,
        length: 0,
        version_from: from,
        version_to: to,
        address_proc: None,
        extra_data: 0,
        name: std::borrow::Cow::Borrowed(name),
        handler: Handler::Rust(handler),
    }
}

/// `SLEG_CONDSTRUCT`: a struct that `handler` saves and loads, saved between `from` and `to`.
pub(crate) const fn sleg_condstruct(
    name: &'static [u8],
    handler: &'static dyn StructHandler,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = sleg_condstructlist(name, handler, from, to);
    sld.cmd = SaveLoadType::SL_STRUCT;
    sld
}

/// `SLEG_STRUCT`: a struct that `handler` saves and loads, saved in every version.
pub(crate) const fn sleg_struct(
    name: &'static [u8],
    handler: &'static dyn StructHandler,
) -> SaveLoad {
    sleg_condstruct(
        name,
        handler,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLEG_STRUCTLIST`: a list of structs that `handler` saves and loads, saved in every
/// version.
pub(crate) const fn sleg_structlist(
    name: &'static [u8],
    handler: &'static dyn StructHandler,
) -> SaveLoad {
    sleg_condstructlist(
        name,
        handler,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_CONDREF`: a reference of type `rt` at `offset` of its object, saved between `from`
/// and `to`.
pub(super) const fn sle_condref(
    name: &'static [u8],
    offset: usize,
    rt: super::SLRefType,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_REF,
        offset,
        VarTypes(rt.0 as u16),
        from,
        to,
    )
}

/// `SLE_REF`: a reference of type `rt` at `offset` of its object, saved in every version.
pub(super) const fn sle_ref(name: &'static [u8], offset: usize, rt: super::SLRefType) -> SaveLoad {
    sle_condref(
        name,
        offset,
        rt,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_SSTR`: a string at `offset` of its object, a `Vec<u8>`, saved in every version.
pub(crate) const fn sle_sstr(name: &'static [u8], offset: usize, conv: VarTypes) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_STDSTR,
        offset,
        conv,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_REFLIST`: a list of references of type `rt` at `offset` of its object, a
/// `VecDeque` of record pointers, saved in every version.
pub(super) const fn sle_reflist(
    name: &'static [u8],
    offset: usize,
    rt: super::SLRefType,
) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_REFLIST,
        offset,
        VarTypes(rt.0 as u16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SLE_GENERAL_NAME` of a variable whose address `address_proc` computes from the object
/// and `extra`, saved between `from` and `to`.
pub(crate) const fn sle_condvar_proc(
    name: &'static [u8],
    address_proc: SaveLoadAddrProc,
    extra: usize,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let mut sld = entry(name, SaveLoadType::SL_VAR, extra, conv, from, to);
    sld.address_proc = Some(address_proc);
    sld
}

/// `sld` with its variable at the address `address_proc` computes from the object and the
/// offset `sld` holds: a member of a state that the object's record points to, or of a
/// process-wide static.
pub(super) const fn through(address_proc: SaveLoadAddrProc, mut sld: SaveLoad) -> SaveLoad {
    sld.address_proc = Some(address_proc);
    sld
}

/// `SLE_CONDSSTR`: a string at `offset` of its object, a `Vec<u8>`, saved between `from` and
/// `to`.
pub(super) const fn sle_condsstr(
    name: &'static [u8],
    offset: usize,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(name, SaveLoadType::SL_STDSTR, offset, conv, from, to)
}

/// `SLE_CONDREFLIST`: a list of references of type `rt` at `offset` of its object, a
/// `VecDeque` of record pointers, saved between `from` and `to`.
pub(super) const fn sle_condreflist(
    name: &'static [u8],
    offset: usize,
    rt: super::SLRefType,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_REFLIST,
        offset,
        VarTypes(rt.0 as u16),
        from,
        to,
    )
}

/// `SLE_CONDREFVECTOR`: a vector of references of type `rt` at `offset` of its object, a
/// `NativeVec` of record pointers, saved between `from` and `to`.
pub(super) const fn sle_condrefvector(
    name: &'static [u8],
    offset: usize,
    rt: super::SLRefType,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_REFVECTOR,
        offset,
        VarTypes(rt.0 as u16),
        from,
        to,
    )
}

/// `SLE_CONDVECTOR`: a `Vec` at `offset` of its object, of elements of the memory type of
/// `conv`, saved between `from` and `to`.
pub(super) const fn sle_condvector(
    name: &'static [u8],
    offset: usize,
    conv: VarTypes,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    entry(name, SaveLoadType::SL_VECTOR, offset, conv, from, to)
}

/// `SLE_SAVEBYTE`: the byte at `offset` of its object, which a save writes to identify the
/// object's type and a load reads itself.
pub(super) const fn sle_savebyte(name: &'static [u8], offset: usize) -> SaveLoad {
    entry(
        name,
        SaveLoadType::SL_SAVEBYTE,
        offset,
        VarTypes(0),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SL_MAX_VERSION,
    )
}

/// `SlVarSize` of a scalar type of at most 32 bits: return expect size in bytes of a `VarType`.
/// Zero for any other type, which the tables refuse at compile time.
pub(crate) const fn var_size(conv: VarTypes) -> usize {
    match mem_type(conv.0 as VarType) {
        VarTypes::SLE_VAR_BL | VarTypes::SLE_VAR_I8 | VarTypes::SLE_VAR_U8 => 1,
        VarTypes::SLE_VAR_I16 | VarTypes::SLE_VAR_U16 => 2,
        VarTypes::SLE_VAR_I32 | VarTypes::SLE_VAR_U32 => 4,
        _ => 0,
    }
}

/// `SaveLoad{name, cmd, conv, length, from, to, address_proc, extra}` of a setting between the
/// versions `from` and `to`, whose variable is at `address_proc(object, extra)`.
pub(crate) const fn setting_save(
    name: &'static [u8],
    cmd: SaveLoadType,
    conv: VarTypes,
    length: usize,
    (from, to): (SaveLoadVersion, SaveLoadVersion),
    (address_proc, extra): (SaveLoadAddrProc, usize),
) -> SaveLoad {
    let mut sld = entry(name, cmd, extra, conv, from, to);
    sld.length = length as u16;
    sld.address_proc = Some(address_proc);
    sld
}

/// `SLC_VAR`: the field `name` of the table, in its original position.
pub(crate) const fn slc_var(name: &'static [u8]) -> SaveLoadCompat {
    SaveLoadCompat {
        null_type: VarTypes::SLE_FILE_U8,
        null_length: 0,
        version_from: SaveLoadVersion::SL_MIN_VERSION,
        version_to: SaveLoadVersion::SL_MAX_VERSION,
        name,
    }
}

/// `SLC_NULL`: `length` bytes no longer used, saved between `from` and `to`.
pub(crate) const fn slc_null(
    length: u16,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoadCompat {
    SaveLoadCompat {
        null_type: VarTypes::SLE_FILE_U8,
        null_length: length,
        version_from: from,
        version_to: to,
        name: b"",
    }
}

impl SaveLoad {
    /// `name`.
    pub(crate) fn name(&self) -> &[u8] {
        &self.name
    }

    /// `conv`.
    pub(crate) fn conv(&self) -> VarType {
        self.conv
    }

    /// `GetVarMemType(conv)`.
    pub(crate) fn mem_type(&self) -> VarTypes {
        mem_type(self.conv)
    }

    /// `length`.
    pub(crate) fn length(&self) -> u16 {
        self.length
    }

    /// The fields the capture of the setting tables prints; a string has no length there, and the
    /// original's type.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn oracle_fields(&self) -> String {
        let Self {
            mut cmd,
            conv,
            mut length,
            version_from,
            version_to,
            ..
        } = *self;
        if cmd == SaveLoadType::SL_RUSTSTR {
            (cmd, length) = (SaveLoadType::SL_STDSTR, 0);
        }
        let cmd = cmd.0;
        format!("{cmd} {conv} {length} {} {}", version_from.0, version_to.0)
    }

    /// `SlIsObjectCurrentlyValid(version_from, version_to)`: is the object valid in the current
    /// savegame version?
    pub(crate) fn is_currently_valid(&self) -> bool {
        self.version_from <= SaveLoadVersion::SAVEGAME_VERSION
            && SaveLoadVersion::SAVEGAME_VERSION < self.version_to
    }

    /// `GetVariableAddress(object, *this)`.
    pub(crate) fn address(&self, object: *mut c_void) -> *mut c_void {
        variable_address(object, self)
    }

    /// A header entry for a field the file declares: `std::move(key)`, `cmd` and `conv`, one
    /// element, every version, with a new `SlSkipHandler` when `skip_handler`.
    pub(super) fn unknown(
        name: Vec<u8>,
        cmd: SaveLoadType,
        conv: VarType,
        skip_handler: bool,
    ) -> Self {
        Self {
            cmd,
            conv,
            length: 1,
            version_from: SaveLoadVersion::SL_MIN_VERSION,
            version_to: SaveLoadVersion::SL_MAX_VERSION,
            address_proc: None,
            extra_data: 0,
            name: std::borrow::Cow::Owned(name),
            handler: if skip_handler {
                Handler::Skip(std::sync::Arc::new(SkipHandler {
                    load_description: std::sync::OnceLock::new(),
                }))
            } else {
                Handler::None
            },
        }
    }

    /// A compat null field: `SL_NULL` of `length` elements of `conv`, saved between `from`
    /// and `to`, with no name.
    pub(super) fn null(
        conv: VarType,
        length: u16,
        from: SaveLoadVersion,
        to: SaveLoadVersion,
    ) -> Self {
        Self {
            cmd: SaveLoadType::SL_NULL,
            conv,
            length,
            version_from: from,
            version_to: to,
            address_proc: None,
            extra_data: 0,
            name: std::borrow::Cow::Borrowed(b""),
            handler: Handler::None,
        }
    }

    /// A copy of the entry of a member of the object, with the member at `offset`.
    pub(super) fn relocated(&self, offset: usize) -> Self {
        let mut sld = self.clone();
        sld.address_proc = Some(member_address);
        sld.extra_data = offset;
        sld
    }

    /// `extra_data`: the offset of a member.
    pub(super) fn offset(&self) -> usize {
        self.extra_data
    }

    /// The entry with the variable's file type alone, which a load skips:
    /// `GetVarFileType(conv) | SLE_VAR_NULL` and no address.
    pub(super) fn skipped(&self) -> Self {
        let mut sld = self.clone();
        let conv = super::file_type(self.conv).or(VarTypes::SLE_VAR_NULL);
        sld.conv = conv.into();
        sld.address_proc = None;
        sld.extra_data = 0;
        sld
    }
}
