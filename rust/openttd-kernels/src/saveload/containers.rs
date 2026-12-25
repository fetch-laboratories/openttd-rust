/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List-like members from `saveload.cpp`: `SlStorageHelper`, `SlRefList`, `SlRefVector`,
//! `SlVector` and their length functions.
//!
//! Only Rust tables have such members: a native table with one is not reached. Their lists
//! and vectors are `VecDeque`s and `Vec`s the codec reaches through their addresses; their
//! vectors of references are the `NativeVec`s of the records, which C++ also reads. A vector is
//! walked in place over its contiguous elements. Nothing a member conversion calls changes the
//! container it walks, as in the original's range loops. Reserving for a corrupt length throws
//! in the original, so that check runs in a native frame.

#![deny(unsafe_code)]
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SLRefType, SaveLoadAction,
    SaveLoadType, SaveLoadVersion, Status, VarType, VarTypes, action, calc_conv_file_len,
    gamma_length, mem_type, native, need_length, not_reached, read_simple_gamma, read_uint16,
    read_uint32, save_load_conv, save_load_ref, set_length, version_before, write_simple_gamma,
};
use crate::industrytype::NativeVec;
use crate::services_assert::native_assert;
use std::collections::VecDeque;
use std::ffi::c_void;

/// One instantiation of `SlStorageHelper`.
#[derive(Clone, Copy)]
enum Storage {
    Vector(RustVector),
    RefList(RustRefList),
}

impl Storage {
    fn size(self, storage: *mut c_void) -> usize {
        match self {
            Self::Vector(vector) => (vector.size)(storage),
            Self::RefList(list) => (list.size)(storage),
        }
    }

    fn clear(self, storage: *mut c_void) {
        match self {
            Self::Vector(vector) => (vector.clear)(storage),
            Self::RefList(list) => (list.clear)(storage),
        }
    }

    fn emplace_back(self, storage: *mut c_void) -> *mut c_void {
        match self {
            Self::Vector(vector) => (vector.emplace_back)(storage),
            Self::RefList(list) => (list.emplace_back)(storage),
        }
    }

    /// `for (auto &item : *list)`: run `f` on each element in order.
    fn for_each(self, storage: *mut c_void, mut f: impl FnMut(*mut c_void) -> Status) -> Status {
        match self {
            Self::Vector(vector) => {
                let data = (vector.data)(storage);
                for i in 0..(vector.size)(storage) {
                    f(data.wrapping_byte_add(i * vector.element_size))?;
                }
                Ok(())
            }
            Self::RefList(list) => {
                for i in 0..(list.size)(storage) {
                    f((list.at)(storage, i))?;
                }
                Ok(())
            }
        }
    }
}

/// `SlStorageHelper::SlCalcLen`: internal templated helper to return the size in bytes of a
/// list-like type.
fn calc_len(
    services: &OpenTTDSaveLoadServices,
    helper: Storage,
    storage: *mut c_void,
    conv: VarType,
    cmd: SaveLoadType,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    native_assert!(cmd == SaveLoadType::SL_VAR || cmd == SaveLoadType::SL_REF);

    let type_size = gamma_length(helper.size(storage)) as i32;
    let item_conv = if cmd == SaveLoadType::SL_VAR {
        conv
    } else {
        VarType::from(VarTypes::SLE_FILE_U32)
    };
    let item_size = i32::from(calc_conv_file_len(services, item_conv)?);
    Ok(helper
        .size(storage)
        .wrapping_mul(item_size as usize)
        .wrapping_add(type_size as usize))
}

/// `SlStorageHelper::SlSaveLoadMember`.
fn save_load_member(
    services: &OpenTTDSaveLoadServices,
    cmd: SaveLoadType,
    item: *mut c_void,
    conv: VarType,
) -> Status {
    match cmd {
        SaveLoadType::SL_VAR => save_load_conv(services, item, conv),
        SaveLoadType::SL_REF => save_load_ref(services, item, conv),
        // An element of the `Vec<Vec<u8>>` a Rust table addresses.
        SaveLoadType::SL_STDSTR => super::object::rust_string(services, item.cast(), conv),
        _ => not_reached(services),
    }
}

/// `SlStorageHelper::SlSaveLoad`: internal templated helper to save/load a list-like type.
fn save_load(
    services: &OpenTTDSaveLoadServices,
    helper: Storage,
    storage: *mut c_void,
    conv: VarType,
    cmd: SaveLoadType,
) -> Status {
    native_assert!(
        cmd == SaveLoadType::SL_VAR
            || cmd == SaveLoadType::SL_REF
            || cmd == SaveLoadType::SL_STDSTR
    );

    match action() {
        SaveLoadAction::SLA_SAVE => {
            write_simple_gamma(helper.size(storage));

            helper.for_each(storage, |item| save_load_member(services, cmd, item, conv))
        }

        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            let length = match cmd {
                SaveLoadType::SL_VAR => {
                    if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
                        read_uint32(services)? as usize
                    } else {
                        read_simple_gamma(services)? as usize
                    }
                }
                SaveLoadType::SL_REF => {
                    if version_before(SaveLoadVersion::SLV_69) {
                        usize::from(read_uint16(services)?)
                    } else if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
                        read_uint32(services)? as usize
                    } else {
                        read_simple_gamma(services)? as usize
                    }
                }
                SaveLoadType::SL_STDSTR => read_simple_gamma(services)? as usize,
                _ => not_reached(services),
            };

            helper.clear(storage);
            match helper {
                Storage::Vector(vector) => {
                    // The capacity check of the original's `std::vector::reserve`. Where the
                    // `Vec` cannot hold a length the native check allows, the reservation fails
                    // through the same native throw, as the original's allocation throws.
                    native((services.vector_length_check)(vector.element_size, length))?;
                    if !(vector.reserve)(storage, length) {
                        native((services.vector_length_check)(
                            vector.element_size,
                            usize::MAX,
                        ))?;
                    }
                }
                // A list reserves nothing, as `std::list` has no `reserve`.
                Storage::RefList(_) => {}
            }

            // Load each value and push to the end of the storage.
            for _ in 0..length {
                let data = helper.emplace_back(storage);
                save_load_member(services, cmd, data, conv)?;
            }
            Ok(())
        }

        SaveLoadAction::SLA_PTRS => {
            helper.for_each(storage, |item| save_load_member(services, cmd, item, conv))
        }

        SaveLoadAction::SLA_NULL => {
            helper.clear(storage);
            Ok(())
        }

        _ => not_reached(services),
    }
}

/// `SlCalcRefListLen`: return the size in bytes of a list.
pub(super) fn calc_ref_list_len(
    services: &OpenTTDSaveLoadServices,
    list: *mut c_void,
    conv: VarType,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let helper = Storage::RefList(rust_ref_list(services, conv));
    calc_len(services, helper, list, conv, SaveLoadType::SL_REF)
}

/// `SlRefList`: save/load a list.
pub(super) fn ref_list(
    services: &OpenTTDSaveLoadServices,
    list: *mut c_void,
    conv: VarType,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_ref_list_len(services, list, conv)?;
        set_length(services, length);
        // Determine length only?
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    let helper = Storage::RefList(rust_ref_list(services, conv));
    save_load(services, helper, list, conv, SaveLoadType::SL_REF)
}

/// `SlCalcRefVectorLen`: return the size in bytes of a vector.
pub(super) fn calc_ref_vector_len(
    services: &OpenTTDSaveLoadServices,
    vector: *mut c_void,
    conv: VarType,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let helper = Storage::Vector(RefVectorOps::of());
    calc_len(services, helper, vector, conv, SaveLoadType::SL_REF)
}

/// `SlRefVector`: save/load a vector.
pub(super) fn ref_vector(
    services: &OpenTTDSaveLoadServices,
    vector: *mut c_void,
    conv: VarType,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_ref_vector_len(services, vector, conv)?;
        set_length(services, length);
        // Determine length only?
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    let helper = Storage::Vector(RefVectorOps::of());
    save_load(services, helper, vector, conv, SaveLoadType::SL_REF)
}

/// The operations of a vector of a Rust table: a `Vec<T>` of integers or strings (`Vec<u8>`), or
/// a `NativeVec` of record pointers.
/// `vector` addresses a live vector that no other borrow reaches while the codec works on
/// it; each operation's borrow ends before it returns.
#[derive(Clone, Copy)]
pub(super) struct RustVector {
    clear: fn(vector: *mut c_void),
    data: fn(vector: *mut c_void) -> *mut c_void,
    element_size: usize,
    emplace_back: fn(vector: *mut c_void) -> *mut c_void,
    /// `reserve(length)`; false when the `Vec` cannot hold `length` elements.
    reserve: fn(vector: *mut c_void, length: usize) -> bool,
    size: fn(vector: *const c_void) -> usize,
}

/// The operations of a `Vec<T>` a Rust table addresses.
struct VecOps<T>(std::marker::PhantomData<T>);

#[allow(
    unsafe_code,
    reason = "the vector a Rust table addresses, reached through its address"
)]
impl<T: Default> VecOps<T> {
    fn clear(vector: *mut c_void) {
        // SAFETY: The contract of `RustVector`.
        unsafe { (*vector.cast::<Vec<T>>()).clear() }
    }

    fn data(vector: *mut c_void) -> *mut c_void {
        // SAFETY: The contract of `RustVector`.
        unsafe { (*vector.cast::<Vec<T>>()).as_mut_ptr().cast() }
    }

    fn emplace_back(vector: *mut c_void) -> *mut c_void {
        // SAFETY: The contract of `RustVector`.
        let vector = unsafe { &mut *vector.cast::<Vec<T>>() };
        vector.push(T::default());
        vector.as_mut_ptr().wrapping_add(vector.len() - 1).cast()
    }

    fn reserve(vector: *mut c_void, length: usize) -> bool {
        // SAFETY: The contract of `RustVector`.
        let vector = unsafe { &mut *vector.cast::<Vec<T>>() };
        vector
            .try_reserve(length.saturating_sub(vector.len()))
            .is_ok()
    }

    fn size(vector: *const c_void) -> usize {
        // SAFETY: The contract of `RustVector`.
        unsafe { (*vector.cast::<Vec<T>>()).len() }
    }
}

impl<T: Default> VecOps<T> {
    /// The operations of `Vec<T>`.
    const fn of() -> RustVector {
        RustVector {
            clear: Self::clear,
            data: Self::data,
            element_size: size_of::<T>(),
            emplace_back: Self::emplace_back,
            reserve: Self::reserve,
            size: Self::size,
        }
    }
}

/// The operations of the `NativeVec` of record pointers a Rust table addresses, whatever the
/// record: every pointer has the same layout.
struct RefVectorOps;

#[expect(
    unsafe_code,
    reason = "the vector a Rust table addresses, reached through its address"
)]
impl RefVectorOps {
    fn clear(vector: *mut c_void) {
        // SAFETY: The contract of `RustVector`.
        unsafe { (*vector.cast::<NativeVec<*mut c_void>>()).clear() }
    }

    fn data(vector: *mut c_void) -> *mut c_void {
        // SAFETY: The contract of `RustVector`.
        unsafe {
            (*vector.cast::<NativeVec<*mut c_void>>())
                .as_mut_ptr()
                .cast()
        }
    }

    fn emplace_back(vector: *mut c_void) -> *mut c_void {
        // SAFETY: The contract of `RustVector`.
        let vector = unsafe { &mut *vector.cast::<NativeVec<*mut c_void>>() };
        vector.push(std::ptr::null_mut());
        vector.as_mut_ptr().wrapping_add(vector.len() - 1).cast()
    }

    fn reserve(vector: *mut c_void, length: usize) -> bool {
        // SAFETY: The contract of `RustVector`.
        let vector = unsafe { &mut *vector.cast::<NativeVec<*mut c_void>>() };
        vector.edit(|vec| vec.try_reserve(length.saturating_sub(vec.len())).is_ok())
    }

    fn size(vector: *const c_void) -> usize {
        // SAFETY: The contract of `RustVector`.
        unsafe { (*vector.cast::<NativeVec<*mut c_void>>()).len() }
    }
}

impl RefVectorOps {
    /// The operations of `NativeVec<*mut c_void>`.
    const fn of() -> RustVector {
        RustVector {
            clear: Self::clear,
            data: Self::data,
            element_size: size_of::<*mut c_void>(),
            emplace_back: Self::emplace_back,
            reserve: Self::reserve,
            size: Self::size,
        }
    }
}

/// `std::list<T *>`'s operations over the `VecDeque<*mut T>` a Rust table addresses, for the
/// record type `T` of one reference type. `list` addresses a live `VecDeque` that no other
/// borrow reaches while the codec works on it; each operation's borrow ends before it
/// returns, and an element's address lasts until the next operation on the list.
#[derive(Clone, Copy)]
pub(super) struct RustRefList {
    /// `&*std::next(begin(), index)`.
    at: fn(list: *mut c_void, index: usize) -> *mut c_void,
    clear: fn(list: *mut c_void),
    emplace_back: fn(list: *mut c_void) -> *mut c_void,
    size: fn(list: *const c_void) -> usize,
}

/// The operations of a `VecDeque<*mut T>` a Rust table addresses.
struct DequeOps<T>(std::marker::PhantomData<T>);

#[expect(
    unsafe_code,
    reason = "the list a Rust table addresses, reached through its address"
)]
impl<T> DequeOps<T> {
    fn at(list: *mut c_void, index: usize) -> *mut c_void {
        // SAFETY: The contract of `RustRefList`.
        let list = unsafe { &mut *list.cast::<VecDeque<*mut T>>() };
        // The codec passes an index below the size.
        let element: *mut *mut T = &raw mut list[index];
        element.cast()
    }

    fn clear(list: *mut c_void) {
        // SAFETY: The contract of `RustRefList`.
        unsafe { (*list.cast::<VecDeque<*mut T>>()).clear() }
    }

    fn emplace_back(list: *mut c_void) -> *mut c_void {
        // SAFETY: The contract of `RustRefList`.
        let list = unsafe { &mut *list.cast::<VecDeque<*mut T>>() };
        list.push_back(std::ptr::null_mut());
        let element: *mut *mut T = list.back_mut().expect("element was just pushed");
        element.cast()
    }

    fn size(list: *const c_void) -> usize {
        // SAFETY: The contract of `RustRefList`.
        unsafe { (*list.cast::<VecDeque<*mut T>>()).len() }
    }
}

impl<T> DequeOps<T> {
    /// The operations of `VecDeque<*mut T>`.
    const fn of() -> RustRefList {
        RustRefList {
            at: Self::at,
            clear: Self::clear,
            emplace_back: Self::emplace_back,
            size: Self::size,
        }
    }
}

/// `SlRefList`'s `VecDeque` of the records of reference type `conv`: a Rust table holds
/// lists of cargo packets, vehicles, link graphs and link graph jobs alone.
fn rust_ref_list(services: &OpenTTDSaveLoadServices, conv: VarType) -> RustRefList {
    // `(SLRefType)conv` narrows to the enum's byte.
    match SLRefType(conv as u8) {
        SLRefType::REF_CARGO_PACKET => DequeOps::<crate::cargopacket::CargoPacket>::of(),
        SLRefType::REF_LINK_GRAPH => DequeOps::<crate::linkgraph::live::LinkGraph>::of(),
        SLRefType::REF_VEHICLE => DequeOps::<crate::vehicle_base::VehicleRecord>::of(),
        SLRefType::REF_LINK_GRAPH_JOB => DequeOps::<crate::linkgraph::job::LinkGraphJob>::of(),
        _ => not_reached(services),
    }
}

/// The `Vec` of the integer memory type of `conv` for a Rust table, or none for another
/// type.
fn rust_integer_vector(conv: VarType) -> Option<RustVector> {
    Some(match mem_type(conv) {
        VarTypes::SLE_VAR_I8 => VecOps::<i8>::of(),
        VarTypes::SLE_VAR_U8 => VecOps::<u8>::of(),
        VarTypes::SLE_VAR_I16 => VecOps::<i16>::of(),
        VarTypes::SLE_VAR_U16 => VecOps::<u16>::of(),
        VarTypes::SLE_VAR_I32 => VecOps::<i32>::of(),
        VarTypes::SLE_VAR_U32 => VecOps::<u32>::of(),
        VarTypes::SLE_VAR_I64 => VecOps::<i64>::of(),
        VarTypes::SLE_VAR_U64 => VecOps::<u64>::of(),
        _ => return None,
    })
}

/// `SlCalcVectorLen`: return the size in bytes of a `std::vector`.
pub(super) fn calc_vector_len(
    services: &OpenTTDSaveLoadServices,
    vector: *mut c_void,
    conv: VarType,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    match rust_integer_vector(conv) {
        Some(helper) => calc_len(
            services,
            Storage::Vector(helper),
            vector,
            conv,
            SaveLoadType::SL_VAR,
        ),
        // `SLE_VAR_BL` is not supported. Strings are a length-prefixed field type in the
        // savegame table format, these may not be directly stored in another length-prefixed
        // container type.
        None => not_reached(services),
    }
}

/// `SlVector`: save/load a `std::vector`.
pub(super) fn vector(
    services: &OpenTTDSaveLoadServices,
    vector: *mut c_void,
    conv: VarType,
) -> Status {
    if let Some(helper) = rust_integer_vector(conv) {
        return save_load(
            services,
            Storage::Vector(helper),
            vector,
            conv,
            SaveLoadType::SL_VAR,
        );
    }
    match mem_type(conv) {
        VarTypes::SLE_VAR_STR => {
            // Strings are a length-prefixed field type in the savegame table format, these
            // may not be directly stored in another length-prefixed container type. This is
            // permitted for load-related actions, because invalid fields of this type are
            // present from SLV_COMPANY_ALLOW_LIST up to SLV_COMPANY_ALLOW_LIST_V2.
            native_assert!(action() != SaveLoadAction::SLA_SAVE);
            let helper = Storage::Vector(VecOps::<Vec<u8>>::of());
            save_load(services, helper, vector, conv, SaveLoadType::SL_STDSTR)
        }
        // `SLE_VAR_BL` is not supported.
        _ => not_reached(services),
    }
}
