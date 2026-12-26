/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to reading and writing `*.ini` files (`ini_type.h`, `ini_load.cpp`).
//!
//! C++ reads the records in place, and changes them through the exports below. A group and an
//! item keep their address until they are removed, however many are added, as those of the
//! original's `std::list` do: C++ holds one while it adds others. A record passed to a function
//! of this module is live, was made by it, and is used by the calling thread alone.

use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::owned_record::Owned;
use crate::services::{ByteSpan, ffi_slice};
use crate::stdio::{position_to_size, read_line, tell_file};
pub use openttd_core::ini_load::IniGroupType;
use openttd_core::ini_load::{IniReader, IniRecords};
use openttd_core::string_validation::str_make_valid;
use std::ffi::c_void;

crate::abi::shared_records! {
    fn abi_record;
    /// `IniItem`: a single "line" in an ini file.
    #[derive(Debug)]
    "OpenTTDIniItem" ["ini"] => pub struct IniItem {
        /// The name of this item.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// The value of this item, empty where it has none.
        pub value: NativeVec<u8> => "RustVector<uint8_t>",
        /// The comment associated with this item.
        pub comment: NativeVec<u8> => "RustVector<uint8_t>",
        /// Whether the item has a value, which may be empty.
        pub has_value: bool,
    }
    /// `IniGroup`: a group within an ini file.
    #[derive(Debug)]
    "OpenTTDIniGroup" ["ini"] => pub struct IniGroup {
        /// All items in the group, which it owns.
        pub items: NativeVec<Owned<IniItem>> => "RustVector<OpenTTDIniItem *>",
        /// Name of group.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Comment for group.
        pub comment: NativeVec<u8> => "RustVector<uint8_t>",
        /// Type of group.
        pub r#type: IniGroupType => "IniGroupType",
    }
    /// `IniLoadFile`: the groups of an ini file.
    #[derive(Debug, Default)]
    "OpenTTDIniLoadFile" ["ini"] => pub struct IniLoadFile {
        /// All groups in the ini, which it owns.
        pub groups: NativeVec<Owned<IniGroup>> => "RustVector<OpenTTDIniGroup *>",
        /// Last comment in file.
        pub comment: NativeVec<u8> => "RustVector<uint8_t>",
        /// List of group names that are lists.
        pub list_group_names: NativeVec<NativeVec<u8>> => "RustVector<RustVector<uint8_t>>",
        /// List of group names that are sequences.
        pub seq_group_names: NativeVec<NativeVec<u8>> => "RustVector<RustVector<uint8_t>>",
    }
}

impl IniItem {
    /// `IniItem::IniItem(name)`: a new item, which has no value.
    pub(crate) fn new(name: &[u8]) -> Self {
        Self {
            name: NativeVec::from_vec(str_make_valid(name)),
            value: NativeVec::new(),
            comment: NativeVec::new(),
            has_value: false,
        }
    }

    /// `SetValue`: replace the current value with another value.
    pub(crate) fn set_value(&mut self, value: &[u8]) {
        self.value = NativeVec::from_vec(value.to_vec());
        self.has_value = true;
    }

    /// `value`: the value, where the item has one.
    pub(crate) fn value(&self) -> Option<&[u8]> {
        self.has_value.then(|| self.value.as_slice())
    }
}

impl IniGroup {
    /// `IniGroup::IniGroup(name, type)`: a new group, with an empty line before it.
    fn new(name: &[u8], r#type: IniGroupType) -> Self {
        Self {
            items: NativeVec::new(),
            name: NativeVec::from_vec(str_make_valid(name)),
            comment: NativeVec::from_vec(b"\n".to_vec()),
            r#type,
        }
    }

    /// `GetItem`: the first item with the given name.
    fn get_item(&self, name: &[u8]) -> Option<&Owned<IniItem>> {
        self.items.iter().find(|item| *item.get().name == *name)
    }

    /// `GetItem`, to read the item.
    pub(crate) fn item(&self, name: &[u8]) -> Option<&IniItem> {
        self.get_item(name).map(Owned::get)
    }

    /// `CreateItem`: create an item with the given name. This does not reuse an existing item
    /// of the same name.
    fn create_item(&mut self, item: IniItem) -> *mut IniItem {
        let item = Owned::new(item);
        let created = item.as_ptr();
        self.items.push(item);
        created
    }

    /// `GetOrCreateItem`: the item with the given name, which is created if it doesn't exist.
    pub(crate) fn get_or_create_item(&mut self, name: &[u8]) -> *mut IniItem {
        let item = self.get_item(name).map(Owned::as_ptr);
        item.unwrap_or_else(|| self.create_item(IniItem::new(name)))
    }

    /// `RemoveItem`: remove every item with the given name.
    pub(crate) fn remove_item(&mut self, name: &[u8]) {
        self.items
            .edit(|items| items.retain(|item| *item.get().name != *name));
    }
}

impl IniLoadFile {
    /// `GetGroup`: the first group with the given name.
    fn get_group(&self, name: &[u8]) -> Option<&Owned<IniGroup>> {
        self.groups.iter().find(|group| *group.get().name == *name)
    }

    /// `GetGroup`, to read the group.
    pub(crate) fn group(&self, name: &[u8]) -> Option<&IniGroup> {
        self.get_group(name).map(Owned::get)
    }

    /// `CreateGroup`: create a group with the given name. This does not reuse an existing group
    /// of the same name.
    fn create_group(&mut self, name: &[u8]) -> *mut IniGroup {
        let named = |names: &NativeVec<NativeVec<u8>>| names.iter().any(|other| **other == *name);
        let mut r#type = IniGroupType::IGT_VARIABLES;
        if named(&self.list_group_names) {
            r#type = IniGroupType::IGT_LIST;
        }
        if named(&self.seq_group_names) {
            r#type = IniGroupType::IGT_SEQUENCE;
        }

        let group = Owned::new(IniGroup::new(name, r#type));
        let created = group.as_ptr();
        self.groups.push(group);
        created
    }

    /// `GetOrCreateGroup`: the group with the given name, which is created if it doesn't exist.
    pub(crate) fn get_or_create_group(&mut self, name: &[u8]) -> *mut IniGroup {
        let group = self.get_group(name).map(Owned::as_ptr);
        group.unwrap_or_else(|| self.create_group(name))
    }

    /// `GetGroup`, to change the group; null where no group has the name.
    pub(crate) fn group_ptr(&self, name: &[u8]) -> *mut IniGroup {
        self.get_group(name)
            .map_or(std::ptr::null_mut(), Owned::as_ptr)
    }

    /// `RemoveGroup`: remove every group whose name starts with the given name.
    fn remove_group(&mut self, name: &[u8]) {
        self.groups
            .edit(|groups| groups.retain(|group| !group.get().name.starts_with(name)));
    }
}

/// `ReportFileError(message)` of the C++ file `target`.
type ReportFileError = unsafe extern "C" fn(target: *mut c_void, message: ByteSpan);

/// The file that is being read, as the reader fills it.
struct Loading {
    ini: *mut IniLoadFile,
    /// The group made last; null before the first.
    group: *mut IniGroup,
    report: ReportFileError,
    target: *mut c_void,
}

#[expect(
    unsafe_code,
    reason = "each step borrows the C++ file's record anew, as a report runs C++"
)]
impl IniRecords for Loading {
    fn create_group(&mut self, name: &[u8], comment: Vec<u8>) -> IniGroupType {
        // SAFETY: `ini` is the live record of `load_from_disk`'s contract, and `group` a group
        // of it that nothing has removed.
        unsafe {
            self.group = (*self.ini).create_group(name);
            (*self.group).comment = NativeVec::from_vec(comment);
            (*self.group).r#type
        }
    }

    fn create_item(&mut self, name: &[u8], comment: Vec<u8>, value: Option<Vec<u8>>) {
        let mut item = IniItem::new(name);
        item.comment = NativeVec::from_vec(comment);
        item.has_value = value.is_some();
        item.value = NativeVec::from_vec(value.unwrap_or_default());
        // SAFETY: The reader makes a group before the first item; as above.
        unsafe { (*self.group).create_item(item) };
    }

    fn report_file_error(&mut self, message: &[u8]) {
        // SAFETY: `load_from_disk`'s contract; no borrow of the record is live.
        unsafe { (self.report)(self.target, ByteSpan::of(message)) };
    }
}

/// `IniLoadFile::LoadFromDisk(filename, subdir)`, from where the file is open: load the Ini
/// file's data from the disk.
///
/// The end of the file is compared before each line only. A last line without a newline in a tar
/// file reads on behind the member, as the original does.
///
/// # Safety
/// `ini` is a live record that holds no group yet, `file` is open and positioned at the start of
/// `size` bytes, and `report` accepts `target`.
#[expect(unsafe_code, reason = "fills the record of the C++ file")]
unsafe fn load_from_disk(
    ini: *mut IniLoadFile,
    file: *mut c_void,
    size: usize,
    report: ReportFileError,
    target: *mut c_void,
) {
    let mut buffer = [0; 1024];
    let mut reader = IniReader::default();
    let mut loading = Loading {
        ini,
        group: std::ptr::null_mut(),
        report,
        target,
    };

    let end = size.wrapping_add(position_to_size(tell_file(file)));

    // for each line in the file
    while position_to_size(tell_file(file)) < end {
        let Some(line) = read_line(file, &mut buffer) else {
            break;
        };
        reader.read_line(line, &mut loading);
    }

    // SAFETY: This function's contract.
    unsafe { (*ini).comment = NativeVec::from_vec(reader.finish()) };
}

impl IniLoadFile {
    /// `IniFile ini{}; ini.LoadFromDisk(filename, subdir)`: a file that cannot be opened gives one
    /// without groups.
    #[expect(unsafe_code, reason = "loads into this function's own record")]
    pub(crate) fn from_disk(filename: &[u8], subdir: Subdirectory) -> Self {
        /// `IniFile::ReportFileError`: `ShowInfo` of the message.
        extern "C" fn report(_: *mut c_void, message: ByteSpan) {
            // SAFETY: The reader's message lives for the call.
            crate::gfxinit::show_info(unsafe { message.bytes() });
        }

        let mut ini = Self::default();
        let mut size = 0;
        // Open the text file in binary mode to prevent end-of-line translations done by ftell()
        // and friends, as defined by K&R.
        let Some(file) = fio_fopen_file(filename, b"rb", subdir, Some(&mut size)) else {
            return ini;
        };
        // SAFETY: The record is this function's own and holds no group, the file is open at the
        // start of its `size` bytes, and `report` reads no target.
        unsafe {
            load_from_disk(
                &raw mut ini,
                file.as_ptr(),
                size,
                report,
                std::ptr::null_mut(),
            );
        }
        ini
    }
}

/// `IniItem::SetValue`: replace the current value with another value.
///
/// # Safety
/// `value` is readable for its length; it may lie in the item's own value.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_item_set_value(item: *mut IniItem, value: ByteSpan) {
    // SAFETY: The module's contract and this function's.
    unsafe {
        crate::owned_bytes::assign(&raw mut (*item).value, value);
        (*item).has_value = true;
    }
}

/// `IniGroup::Clear`: clear all items in the group.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_ini_group_clear(group: &mut IniGroup) {
    group.items.clear();
}

/// `IniGroup::CreateItem`.
///
/// # Safety
/// `name` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_group_create_item(
    group: &mut IniGroup,
    name: ByteSpan,
) -> *mut IniItem {
    // SAFETY: This function's contract.
    group.create_item(IniItem::new(unsafe { name.bytes() }))
}

/// `IniGroup::GetItem`: null where no item has the name.
///
/// # Safety
/// `name` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_group_get_item(
    group: &IniGroup,
    name: ByteSpan,
) -> *mut IniItem {
    // SAFETY: This function's contract.
    let item = group.get_item(unsafe { name.bytes() });
    item.map_or(std::ptr::null_mut(), Owned::as_ptr)
}

/// `IniGroup::GetOrCreateItem`: get the item with the given name, and if it doesn't exist create
/// a new item.
///
/// # Safety
/// `name` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_group_get_or_create_item(
    group: &mut IniGroup,
    name: ByteSpan,
) -> *mut IniItem {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    group.get_or_create_item(name)
}

/// `IniGroup::RemoveItem`.
///
/// # Safety
/// `name` is readable for its length and no part of the group.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_group_remove_item(group: &mut IniGroup, name: ByteSpan) {
    // SAFETY: This function's contract.
    group.remove_item(unsafe { name.bytes() });
}

/// `IniLoadFile::IniLoadFile`: fill uninitialized storage with a file of no group, whose
/// groups with the names `list_names` and `seq_names` will be `IGT_LIST` and `IGT_SEQUENCE`.
///
/// # Safety
/// `ini` is writable storage for a record, and each list has its count of readable names.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that fills the caller's storage")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_construct(
    ini: *mut IniLoadFile,
    list_names: *const ByteSpan,
    list_count: usize,
    seq_names: *const ByteSpan,
    seq_count: usize,
) {
    // SAFETY: This function's contract.
    let copy = |names: *const ByteSpan, count: usize| unsafe {
        let names = ffi_slice(names, count).iter();
        NativeVec::from_vec(names.map(|&name| crate::owned_bytes::copy(name)).collect())
    };
    let record = IniLoadFile {
        list_group_names: copy(list_names, list_count),
        seq_group_names: copy(seq_names, seq_count),
        ..IniLoadFile::default()
    };
    // SAFETY: This function's contract; the storage holds no record yet.
    unsafe { ini.write(record) };
}

/// `IniLoadFile::~IniLoadFile`.
///
/// # Safety
/// No caller uses the record or anything in it afterwards.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that ends the caller's record")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_destroy(ini: *mut IniLoadFile) {
    // SAFETY: This function's contract.
    unsafe { ini.drop_in_place() };
}

/// `IniLoadFile::GetGroup`: null where no group has the name.
///
/// # Safety
/// `name` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_get_group(
    ini: &IniLoadFile,
    name: ByteSpan,
) -> *mut IniGroup {
    // SAFETY: This function's contract.
    let group = ini.get_group(unsafe { name.bytes() });
    group.map_or(std::ptr::null_mut(), Owned::as_ptr)
}

/// `IniLoadFile::GetOrCreateGroup`: get the group with the given name, and if it doesn't exist
/// create a new group.
///
/// # Safety
/// `name` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_get_or_create_group(
    ini: &mut IniLoadFile,
    name: ByteSpan,
) -> *mut IniGroup {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    ini.get_or_create_group(name)
}

/// `IniLoadFile::LoadFromDisk`, from where the file is open.
///
/// # Safety
/// As [`load_from_disk`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that fills the caller's record")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_load(
    ini: *mut IniLoadFile,
    file: *mut c_void,
    size: usize,
    report: ReportFileError,
    target: *mut c_void,
) {
    // SAFETY: This function's contract.
    unsafe { load_from_disk(ini, file, size, report, target) };
}

/// `IniLoadFile::RemoveGroup`.
///
/// # Safety
/// `name` is readable for its length and no part of the file.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_remove_group(
    ini: &mut IniLoadFile,
    name: ByteSpan,
) {
    // SAFETY: This function's contract.
    ini.remove_group(unsafe { name.bytes() });
}
