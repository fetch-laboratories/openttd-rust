/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GRPS` rows of old saves over the production group pool, and `AfterLoadGame`'s two group
//! conversions over the groups they give. Expectations follow `group_sl.cpp` and
//! `afterload.cpp`.
#![deny(unsafe_code)]

use super::super::strings_sl::{initialize_old_names, reset_old_names, with_old_names};
use super::GRPS;
use crate::afterload::{
    openttd_rust_afterload_group_numbers, openttd_rust_afterload_group_replace_flags,
};
use crate::company_type::CompanyID;
use crate::group::fixture::TestGroups;
use crate::group::{GroupFlag, GroupFlags, GroupRef};
use crate::group_type::GroupID;
use crate::saveload::SaveLoadVersion;
use crate::saveload::test_codec::{CH_ARRAY, TestCodec, array};
use crate::services::Services;
use crate::test_kit::TestCompanies;

/// The string ID of the old custom name `index`, as the file holds it.
fn old_name(index: u16) -> [u8; 2] {
    ((15 << 11) | index).to_be_bytes()
}

/// A row before `SLV_84`: its name, the two bytes before `SLV_164`, its owner, its vehicle type
/// and its old replace protection.
fn row(name: u16, owner: u8, replace_protection: u8) -> Vec<u8> {
    [&old_name(name)[..], &[0, 0, owner, 1, replace_protection]].concat()
}

/// Rows from before `SLV_84` take their names from the old name array, one with no such name
/// included, and have no parent. Any old replace protection becomes the flag, and a company
/// that keeps the length gives its groups the wagon removal. Before `SLV_GROUP_NUMBERS` the
/// index is the number, of which 0 reserves nothing; from it the saved number is reserved.
#[test]
fn old_groups_are_converted() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _groups = TestGroups::new();
    let mut codec = TestCodec::new(SaveLoadVersion(83));
    initialize_old_names();
    with_old_names(|names| names[2] = b"Coal\0".to_vec());
    let rows = [row(2, 0, 1), row(3, 0, 0), row(2, 1, 2), row(3, 1, 0)];
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let loaded = codec.load(&GRPS, &array(CH_ARRAY, None, &rows));
    reset_old_names();
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let names: Vec<_> = GroupRef::iterate().map(name).collect();
    assert_eq!(names, [&b"Coal"[..], b"", b"Coal", b""]);
    assert!(GroupRef::iterate().all(|g| g.parent() == GroupID::Invalid));

    let mut companies = TestCompanies::new();
    let keeps = companies.add(CompanyID::from_base(0), |c| {
        c.settings.renew_keep_length = true;
    });
    let other = companies.add(CompanyID::from_base(1), |_| {});
    let _identity = crate::test_kit::install_company_identity(
        companies.identity(&crate::test_tables::COMPANY_IDENTITY),
    );
    let shared = Services {
        company_identity: crate::test_kit::company_identity,
        ..crate::test_tables::SHARED
    };

    openttd_rust_afterload_group_replace_flags(&shared);
    let protection = GroupFlags::from_element(GroupFlag::ReplaceProtection);
    let removal = GroupFlags::from_element(GroupFlag::ReplaceWagonRemoval);
    let flags: Vec<_> = GroupRef::iterate().map(GroupRef::flags).collect();
    assert_eq!(
        flags,
        [protection | removal, removal, protection, GroupFlags::EMPTY]
    );

    let numbers = || {
        GroupRef::iterate()
            .map(GroupRef::number)
            .collect::<Vec<_>>()
    };
    openttd_rust_afterload_group_numbers(&shared);
    assert_eq!(numbers(), [0, 1, 2, 3]);
    // Company 0 uses 1, and company 1 uses 2 and 3.
    assert_eq!(keeps.freegroups().next_id(), 2);
    assert_eq!(other.freegroups().next_id(), 1);
    other.freegroups().use_id(1);
    assert_eq!(other.freegroups().next_id(), 4);

    codec.set_version(SaveLoadVersion::SLV_GROUP_NUMBERS);
    GroupRef::get(GroupID::from_base(0)).set_number(2);
    openttd_rust_afterload_group_numbers(&shared);
    assert_eq!(numbers(), [2, 1, 2, 3]);
    assert_eq!(keeps.freegroups().next_id(), 3);
}

/// The group's name.
#[expect(unsafe_code, reason = "reads a live group of the test")]
fn name(g: GroupRef) -> Vec<u8> {
    // SAFETY: A live group, borrowed for the copy only.
    unsafe { &(*g.0).name }.to_vec()
}
