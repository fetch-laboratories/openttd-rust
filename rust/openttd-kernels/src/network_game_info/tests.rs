/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the game information, whose expected values follow `network_game_info.cpp`.

use super::{
    NamedGRFIdentifier, NetworkGameInfo, NewGRFLookupTable, NewGRFSerializationType,
    deserialize_grf_identifier_with_name, deserialize_network_game_info, is_compatible_with,
    make_network_revision, recv_date,
};
use crate::industrytype::NativeVec;
use crate::network_config::NETWORK_REVISION_LENGTH;
use crate::newgrf_config::{self, GRFConfig, GRFConfigFlag, GRFIdentifier, GRFStatus};
use crate::packet::State as Packet;
use crate::rev::RevisionVariables;
use crate::services::ByteSpan;
use crate::timer_game_calendar::CalendarTime;

/// A received packet of `bytes`.
fn packet(bytes: &[&[u8]]) -> Packet {
    let mut p = Packet::new(1000, crate::network_core::test_socket());
    for bytes in bytes {
        p.send_bytes(bytes);
    }
    p
}

/// A game info of version 6 whose `NewGRF`s are indices in the lookup table: the indices known
/// to the table are stored up to the first unknown one, which ends the read there, as does a
/// reader without a table before the first.
#[test]
#[expect(unsafe_code, reason = "reads the test's own packets")]
fn lookup_ids_are_read_up_to_the_first_unknown_one() {
    let scanned = GRFIdentifier {
        grfid: 0x0102_0304,
        md5sum: [7; 16],
    };
    let mut config = GRFConfig::new(NativeVec::from_vec(b"seven.grf".to_vec()));
    config.ident = scanned;
    let all = newgrf_config::openttd_rust_all_grfs();
    newgrf_config::insert_grf_config(all, 0, newgrf_config::new_config(config));

    // The table: 5 is a scanned NewGRF, and 6 one that this side does not have.
    let mut table = NewGRFLookupTable::new();
    for (index, id, md5sum, name) in [
        (5, 0x0102_0304_u32, [7_u8; 16], &b"Seven\0"[..]),
        (6, 0x0102_0305, [8; 16], b"Eight\0"),
    ] {
        let mut p = packet(&[&id.to_le_bytes(), &md5sum, name]);
        let grf = table.entry(index).or_insert(NamedGRFIdentifier::new());
        // SAFETY: A live packet that holds the whole entry.
        unsafe { deserialize_grf_identifier_with_name(&raw mut p, grf) };
    }

    let read = |newgrf_lookup_table: Option<&NewGRFLookupTable>| {
        let mut p = packet(&[
            &[6, NewGRFSerializationType::NST_LOOKUP_ID.0],
            &3_u32.to_le_bytes(),
            b"script\0",
            &[4],
            &5_u32.to_le_bytes(),
            &6_u32.to_le_bytes(),
            &9_u32.to_le_bytes(),
            &5_u32.to_le_bytes(),
            // What a full read would take for the dates and more.
            &[1; 60],
        ]);
        let mut info = NetworkGameInfo::new();
        // SAFETY: A live packet, whose NewGRFs are indices.
        unsafe { deserialize_network_game_info(&raw mut p, &raw mut info, newgrf_lookup_table) };
        (info, p.position)
    };

    let (info, position) = read(Some(&table));
    assert_eq!(info.gamescript_version, 3);
    assert_eq!(info.gamescript_name.as_slice(), b"script");
    assert_eq!(position, 2 + 4 + 7 + 1 + 3 * 4);
    assert_eq!(info.grfconfig.len(), 2);
    // SAFETY: The info owns its configs.
    let [seven, eight] = [0, 1].map(|i| unsafe { &*info.grfconfig[i] });
    assert_eq!(seven.ident.grfid, scanned.grfid);
    assert_eq!(seven.ident.md5sum, scanned.md5sum);
    assert_eq!(seven.filename.as_slice(), b"seven.grf");
    assert_eq!(seven.status, GRFStatus::GCS_UNKNOWN);
    assert_eq!(eight.ident.grfid, 0x0102_0305);
    assert_eq!(eight.ident.md5sum, [8; 16]);
    assert_eq!(eight.filename.as_slice(), b"");
    assert_eq!(eight.status, GRFStatus::GCS_NOT_FOUND);
    // SAFETY: The name lives as long as the config.
    assert_eq!(unsafe { eight.get_name().bytes() }, b"Eight");
    assert!(seven.flags.test(GRFConfigFlag::Copy) && eight.flags.test(GRFConfigFlag::Copy));
    // Nothing behind the return is stored, the estimate of an older server's ticks included.
    assert_eq!(info.calendar_date.base(), 0);
    assert_eq!((info.companies_max, info.ticks_playing), (0, 0));

    let (info, position) = read(None);
    assert_eq!(info.gamescript_name.as_slice(), b"script");
    assert_eq!((info.grfconfig.len(), position), (0, 2 + 4 + 7 + 1));
    newgrf_config::clear_grf_config_list(all);
}

/// A received date is clamped as an `int`: one past the last becomes the last, and one past
/// `INT32_MAX`, which is negative there, becomes 0.
#[test]
#[expect(unsafe_code, reason = "reads the test's own packets")]
fn a_received_date_is_clamped_as_an_int() {
    let last = CalendarTime::MAX_DATE.base();
    for (sent, date) in [
        (0, 0),
        (730_000, 730_000),
        (last.cast_unsigned() + 1, last),
        (0x7FFF_FFFF, last),
        (0x8000_0000, 0),
        (0xFFFF_FFFF, 0),
    ] {
        let mut p = packet(&[&sent.to_le_bytes()]);
        // SAFETY: A live packet that holds the date.
        assert_eq!(unsafe { recv_date(&raw mut p) }.base(), date, "{sent:#x}");
    }
}

/// `GetNetworkRevisionString` of a build.
fn revision(revision: &'static [u8], hash: &'static [u8], modified: u8, tagged: bool) -> Vec<u8> {
    let network_revision = make_network_revision(&RevisionVariables {
        build_date: ByteSpan::EMPTY,
        content_version: ByteSpan::EMPTY,
        newgrf_version: 0,
        revision: ByteSpan::of(revision),
        revision_hash: ByteSpan::of(hash),
        revision_modified: modified,
        revision_year: crate::services::ByteSpan::EMPTY,
        revision_tagged: u8::from(tagged),
    });
    assert!(network_revision.len() < NETWORK_REVISION_LENGTH);
    network_revision
}

/// A tagged build's network revision is its revision, cut where it is too long. Any other's ends
/// in the letter of its state and the first ten digits of its hash, in place of what follows the
/// last dash, and further to the front where the string would become too long.
#[test]
fn the_network_revision_ends_in_the_hash_of_an_untagged_build() {
    const HASH: &[u8] = b"0123456789abcdef0123456789abcdef01234567";
    assert_eq!(revision(b"15.3", HASH, 0, true), b"15.3");
    assert_eq!(revision(b"15.3-beta1", HASH, 2, true), b"15.3-beta1");
    let long = b"abcdefghijklmnopqrstuvwxyz0123456789";
    assert_eq!(revision(&long[..32], HASH, 0, true), &long[..32]);
    assert_eq!(revision(&long[..33], HASH, 0, true), &long[..32]);

    let date = b"20261227-master-g0123456789";
    assert_eq!(
        revision(date, HASH, 0, false),
        b"20261227-master-g0123456789"
    );
    assert_eq!(
        revision(date, HASH, 1, false),
        b"20261227-master-u0123456789"
    );
    assert_eq!(
        revision(date, HASH, 2, false),
        b"20261227-master-m0123456789"
    );
    // Without a hash in the revision, and with a hash that is short.
    assert_eq!(
        revision(b"norev000", HASH, 1, false),
        b"norev000-u0123456789"
    );
    assert_eq!(revision(b"norev000", b"", 1, false), b"norev000-u");
    // The last position that leaves room is 20, for 32 bytes with the suffix's 12.
    let twenty = b"20261227-abcdefghijk-g0123456789";
    assert_eq!(revision(twenty, HASH, 0, false), twenty);
    assert_eq!(
        revision(b"20261227-abcdefghijkl-g0123456789", HASH, 0, false),
        twenty
    );
    assert_eq!(
        revision(&long[..], HASH, 2, false),
        b"abcdefghijklmnopqrst-m0123456789"
    );
}

/// Untagged builds are compatible when their hashes with the letter are, unless one alone is for
/// debugging; a tagged one only with the same string.
#[test]
fn compatible_versions_share_their_hash() {
    let ours = b"20261227-master-g0123456789";
    assert!(is_compatible_with(ours, false, ours));
    assert!(is_compatible_with(ours, false, b"other-branch-g0123456789"));
    assert!(!is_compatible_with(
        ours,
        false,
        b"20261227-master-m0123456789"
    ));
    assert!(!is_compatible_with(
        ours,
        false,
        b"20261227-master-g0123456780"
    ));
    assert!(!is_compatible_with(ours, false, b"15.3"));
    // Two strings without a dash both have the empty hash.
    assert!(is_compatible_with(b"15.3", false, b"14.1"));

    assert!(is_compatible_with(b"1.9.0-beta1", true, b"1.9.0-beta1"));
    assert!(!is_compatible_with(b"2.0.0-beta1", true, b"1.9.0-beta1"));

    for (debugging, other) in [
        (&b"dbg_seed-g0123456789"[..], &b"dbg_sync-g0123456789"[..]),
        (b"dbg_sync-g0123456789", b"dbg_seed-g0123456789"),
    ] {
        assert!(!is_compatible_with(ours, false, debugging));
        assert!(!is_compatible_with(debugging, false, ours));
        assert!(!is_compatible_with(debugging, false, other));
        let same_kind = [debugging, b""].concat();
        assert!(is_compatible_with(debugging, false, &same_kind));
    }
    assert!(is_compatible_with(
        b"dbg_seed1-g0123456789",
        false,
        b"dbg_seed2-g0123456789"
    ));
}
