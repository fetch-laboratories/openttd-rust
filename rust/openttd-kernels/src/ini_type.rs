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
//! of this module is live, was made by it, and is used by the calling thread alone. The
//! original's `seq_group_names` serves its build tools, whose reader is their own.

use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::owned_record::Owned;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio::{position_to_size, read_line, tell_file};
pub use openttd_core::ini_load::IniGroupType;
use openttd_core::ini_load::{IniReader, IniRecords};
use openttd_core::string_validation::str_make_valid;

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

    /// All items in the group.
    pub(crate) fn items(&self) -> impl Iterator<Item = &IniItem> {
        self.items.iter().map(Owned::get)
    }

    /// `SetComment`: replace the comment before the group.
    pub(crate) fn set_comment(&mut self, comment: &[u8]) {
        self.comment = NativeVec::from_vec(comment.to_vec());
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
    pub(crate) fn create_item(&mut self, name: &[u8]) -> &mut IniItem {
        self.items.push(Owned::new(IniItem::new(name)));
        let last = self.items.len() - 1;
        self.items[last].get_mut()
    }

    /// `GetOrCreateItem`: the item with the given name, which is created if it doesn't exist.
    pub(crate) fn get_or_create_item(&mut self, name: &[u8]) -> &mut IniItem {
        let index = self.items().position(|item| *item.name == *name);
        match index {
            Some(index) => self.items[index].get_mut(),
            None => self.create_item(name),
        }
    }

    /// `RemoveItem`: remove every item with the given name.
    pub(crate) fn remove_item(&mut self, name: &[u8]) {
        self.items
            .edit(|items| items.retain(|item| *item.get().name != *name));
    }
}

impl IniLoadFile {
    /// `IniLoadFile::IniLoadFile`: a file of no group, whose groups with the names
    /// `list_group_names` will be `IGT_LIST`.
    pub(crate) fn new(list_group_names: &[&[u8]]) -> Self {
        let names = list_group_names.iter();
        Self {
            list_group_names: NativeVec::from_vec(
                names
                    .map(|name| NativeVec::from_vec(name.to_vec()))
                    .collect(),
            ),
            ..Self::default()
        }
    }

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
    fn create_group(&mut self, name: &[u8]) -> &mut IniGroup {
        let mut r#type = IniGroupType::IGT_VARIABLES;
        if self.list_group_names.iter().any(|other| **other == *name) {
            r#type = IniGroupType::IGT_LIST;
        }

        self.groups.push(Owned::new(IniGroup::new(name, r#type)));
        let last = self.groups.len() - 1;
        self.groups[last].get_mut()
    }

    /// `GetOrCreateGroup`: the group with the given name, which is created if it doesn't exist.
    pub(crate) fn get_or_create_group(&mut self, name: &[u8]) -> &mut IniGroup {
        let mut groups = self.groups.iter().map(Owned::get);
        let index = groups.position(|group| *group.name == *name);
        match index {
            Some(index) => self.groups[index].get_mut(),
            None => self.create_group(name),
        }
    }

    /// `GetGroup`, to change the group.
    pub(crate) fn group_mut(&mut self, name: &[u8]) -> Option<&mut IniGroup> {
        let mut groups = self.groups.iter_mut().map(Owned::get_mut);
        groups.find(|group| *group.name == *name)
    }

    /// `RemoveGroup`: remove every group whose name starts with the given name.
    pub(crate) fn remove_group(&mut self, name: &[u8]) {
        self.groups
            .edit(|groups| groups.retain(|group| !group.get().name.starts_with(name)));
    }
}

/// The file that is being read, as the reader fills it.
struct Loading<'a>(&'a mut IniLoadFile);

impl IniRecords for Loading<'_> {
    fn create_group(&mut self, name: &[u8], comment: Vec<u8>) -> IniGroupType {
        let group = self.0.create_group(name);
        group.comment = NativeVec::from_vec(comment);
        group.r#type
    }

    fn create_item(&mut self, name: &[u8], comment: Vec<u8>, value: Option<Vec<u8>>) {
        let group = self.0.groups.last_mut();
        // The reader makes a group before the first item.
        let item = group.expect("a group").get_mut().create_item(name);
        item.comment = NativeVec::from_vec(comment);
        item.has_value = value.is_some();
        item.value = NativeVec::from_vec(value.unwrap_or_default());
    }

    /// `IniFile::ReportFileError`: report an error about the file contents.
    fn report_file_error(&mut self, message: &[u8]) {
        crate::gfxinit::show_info(message);
    }
}

impl IniLoadFile {
    /// `LoadFromDisk`: load the Ini file's data from the disk. A file that cannot be opened
    /// leaves this one without groups; nothing has been loaded yet.
    ///
    /// The end of the file is compared before each line only. A last line without a newline in a
    /// tar file reads on behind the member, as the original does.
    pub(crate) fn load_from_disk(&mut self, filename: &[u8], subdir: Subdirectory) {
        native_assert!(self.groups.is_empty());

        let mut size = 0;
        // Open the text file in binary mode to prevent end-of-line translations done by ftell()
        // and friends, as defined by K&R.
        let Some(file) = fio_fopen_file(filename, b"rb", subdir, Some(&mut size)) else {
            return;
        };
        let file = file.as_ptr();

        let mut buffer = [0; 1024];
        let mut reader = IniReader::default();
        let end = size.wrapping_add(position_to_size(tell_file(file)));

        // for each line in the file
        while position_to_size(tell_file(file)) < end {
            let Some(line) = read_line(file, &mut buffer) else {
                break;
            };
            reader.read_line(line, &mut Loading(self));
        }

        self.comment = NativeVec::from_vec(reader.finish());
    }

    /// `IniFile ini{}; ini.LoadFromDisk(filename, subdir)`.
    pub(crate) fn from_disk(filename: &[u8], subdir: Subdirectory) -> Self {
        let mut ini = Self::default();
        ini.load_from_disk(filename, subdir);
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
    group.create_item(unsafe { name.bytes() })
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

/// `IniFile::IniFile`: fill uninitialized storage with a file of no group.
///
/// # Safety
/// `ini` is writable storage for a record.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that fills the caller's storage")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_construct(ini: *mut IniLoadFile) {
    // SAFETY: This function's contract; the storage holds no record yet.
    unsafe { ini.write(IniLoadFile::default()) };
}

/// `IniFile::~IniFile`.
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

/// `IniLoadFile::LoadFromDisk`.
///
/// # Safety
/// `filename` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_load_file_load_from_disk(
    ini: &mut IniLoadFile,
    filename: ByteSpan,
    subdir: Subdirectory,
) {
    // SAFETY: This function's contract.
    ini.load_from_disk(unsafe { filename.bytes() }, subdir);
}
