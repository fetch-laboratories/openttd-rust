/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the game information, whose expected values follow `network_game_info.cpp`.

use super::{
    NamedGRFIdentifier, NetworkGameInfo, NewGRFLookupTable, NewGRFSerializationType,
    check_game_compatibility, deserialize_grf_identifier_with_name, deserialize_network_game_info,
    is_compatible_with, make_network_revision, recv_date,
};
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::network_config::{NETWORK_NAME_LENGTH, NETWORK_REVISION_LENGTH};
use crate::newgrf_config::{self, GRFConfig, GRFConfigFlag, GRFIdentifier, GRFStatus};
use crate::packet::State as Packet;
use crate::rev::RevisionVariables;
use crate::services::ByteSpan;
use crate::services_assert::isolate_test;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_tick::DAY_TICKS;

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

/// Wire builder matching `network_game_info.h` across protocol versions 1..=7.
#[derive(Clone, Copy)]
struct WireGameInfo<'a> {
    version: u8,
    storage: u8,
    revision: &'a [u8],
    name: &'a [u8],
    date: u32,
    start: u32,
    landscape: u8,
    names: bool,
}

impl WireGameInfo<'_> {
    const REVISION: &'static [u8] = b"20261227-fixture-g14ec60f248";
    const GRF_ID: u32 = u32::from_le_bytes(*b"OR\x13\x94");
    const LATER_ID: u32 = u32::from_le_bytes(*b"OR\x13\x95");
    const KNOWN_MD5: [u8; 16] = [0xAA; 16];
    const LATER_MD5: [u8; 16] = [0xBB; 16];
    const NONE_MD5: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

    const fn v(version: u8) -> Self {
        Self {
            version,
            storage: 1,
            revision: Self::REVISION,
            name: b"Server730",
            date: 730_000,
            start: 712_000,
            landscape: 1,
            names: true,
        }
    }

    fn encode(self) -> Vec<u8> {
        let mut out = vec![self.version];
        if self.version >= 7 {
            out.extend_from_slice(&0x0012_3456_789A_u64.to_le_bytes());
        }
        if self.version >= 6 {
            out.push(self.storage);
        }
        if self.version >= 5 {
            out.extend_from_slice(&574_u32.to_le_bytes());
            out.extend_from_slice(b"Script730\0");
        }
        if self.version >= 4 {
            out.push(4);
            for (grfid, md5, name) in [
                (Self::GRF_ID, Self::KNOWN_MD5, &b"Known by the server"[..]),
                (Self::GRF_ID, [0u8; 16], &b"Another version"[..]),
                (Self::LATER_ID, Self::LATER_MD5, &b"Later on the server"[..]),
                (u32::from_le_bytes(*b"NONE"), Self::NONE_MD5, &b""[..]),
            ] {
                out.extend_from_slice(&grfid.to_le_bytes());
                out.extend_from_slice(&md5);
                if self.version >= 6 && self.storage == 1 {
                    if self.names {
                        out.extend_from_slice(name);
                    }
                    out.push(0);
                }
            }
        }
        if self.version >= 3 {
            out.extend_from_slice(&self.date.to_le_bytes());
            out.extend_from_slice(&self.start.to_le_bytes());
        }
        if self.version >= 2 {
            out.extend_from_slice(&[9, 3, 77]);
        }
        out.extend_from_slice(self.name);
        out.push(0);
        out.extend_from_slice(self.revision);
        out.push(0);
        if self.version < 6 {
            out.push(2);
        }
        out.extend_from_slice(&[1, 25, 7, 4]);
        if self.version < 3 {
            out.extend_from_slice(&20_000_u16.to_le_bytes());
            out.extend_from_slice(&11_000_u16.to_le_bytes());
        }
        if self.version < 6 {
            out.extend_from_slice(b"An old map\0");
        }
        out.extend_from_slice(&512_u16.to_le_bytes());
        out.extend_from_slice(&1024_u16.to_le_bytes());
        out.push(self.landscape);
        out.push(1);
        out
    }
}

extern "C" fn fixture_revision() -> *const RevisionVariables {
    crate::test_kit::leak(RevisionVariables {
        build_date: ByteSpan::EMPTY,
        content_version: ByteSpan::EMPTY,
        newgrf_version: 0,
        revision: ByteSpan::of(WireGameInfo::REVISION),
        revision_hash: ByteSpan::of(b"14ec60f248547d4d062a1160f0fc26d742319888"),
        revision_modified: 0,
        revision_year: ByteSpan::EMPTY,
        revision_tagged: 0,
    })
}

#[expect(unsafe_code, reason = "reads the test's own packets and GRF configs")]
fn decode_info(shared: &crate::services::Services, wire: &[u8]) -> NetworkGameInfo {
    let mut p = packet(&[wire]);
    let mut info = NetworkGameInfo::new();
    // SAFETY: Both packet and info are live test locals.
    unsafe {
        deserialize_network_game_info(&raw mut p, &raw mut info, None);
        check_game_compatibility(shared, &raw mut info);
    }
    info
}

#[expect(unsafe_code, reason = "reads the test's own GRF configs")]
fn assert_versions_0_to_8(shared: &crate::services::Services) {
    // V0 and V8 are outside 1..=7: nothing is read past the version byte.
    for bad in [0_u8, 8] {
        let mut wire = WireGameInfo::v(7).encode();
        wire[0] = bad;
        let info = decode_info(shared, &wire);
        assert_eq!(info.server_name.as_slice(), b"", "V{bad}");
        assert_eq!(
            (
                info.ticks_playing,
                info.grfconfig.len(),
                info.compatibility.is_compatible()
            ),
            (0, 0, false),
            "V{bad}"
        );
    }

    // V1 through V7: verify version-gated fields and tick estimation for < 7.
    let base_1920 = CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base();
    for version in 1..=7_u8 {
        let info = decode_info(shared, &WireGameInfo::v(version).encode());
        assert_eq!(info.server_name.as_slice(), b"Server730", "V{version}");
        assert_eq!(
            info.server_revision.as_slice(),
            WireGameInfo::REVISION,
            "V{version}"
        );
        assert_eq!(
            (
                info.use_password,
                info.clients_max,
                info.clients_on,
                info.spectators_on,
                info.map_width,
                info.map_height,
                info.dedicated,
                info.landscape,
                info.compatibility.version_compatible(),
            ),
            (true, 25, 7, 4, 512, 1024, true, LandscapeType::Arctic, true),
            "V{version}"
        );
        assert_eq!(
            (info.companies_max, info.companies_on),
            if version >= 2 { (9, 3) } else { (0, 0) },
            "V{version}"
        );
        assert_eq!(
            (info.calendar_date.base(), info.calendar_start.base()),
            if version >= 3 {
                (730_000, 712_000)
            } else {
                (base_1920 + 20_000, base_1920 + 11_000)
            },
            "V{version}"
        );
        if version >= 4 {
            assert_eq!(
                (info.grfconfig.len(), info.compatibility.is_compatible()),
                (4, false),
                "V{version}"
            );
            // SAFETY: Live owned GRFConfig pointers.
            let (first, second) = unsafe { (&*info.grfconfig[0], &*info.grfconfig[1]) };
            assert_eq!(first.status, GRFStatus::GCS_UNKNOWN, "V{version}");
            assert_eq!(first.filename.as_slice(), b"offered.grf", "V{version}");
            assert_eq!(second.status, GRFStatus::GCS_NOT_FOUND, "V{version}");
            if version >= 6 {
                // SAFETY: `second` owns its name.
                let name = unsafe { second.get_name().bytes() };
                assert_eq!(name, b"Another version", "V{version}");
            }
        } else {
            assert_eq!(
                (info.grfconfig.len(), info.compatibility.is_compatible()),
                (0, true),
                "V{version}"
            );
        }
        assert_eq!(
            (info.gamescript_version, info.gamescript_name.as_slice()),
            if version >= 5 {
                (574, &b"Script730"[..])
            } else {
                (0, &b""[..])
            },
            "V{version}"
        );
        let expected_ticks = if version >= 7 {
            0x0012_3456_789A
        } else {
            let days = info.calendar_date.base() - info.calendar_start.base();
            u64::from(days.cast_unsigned()) * u64::from(DAY_TICKS.cast_unsigned())
        };
        assert_eq!(info.ticks_playing, expected_ticks, "V{version}");
    }
}

#[expect(unsafe_code, reason = "reads the test's own GRF configs")]
fn assert_storage_and_edge_cases(shared: &crate::services::Services) {
    // V6/V7 with storage S0, S2 (lookup ID without table -> abort early), and S3 (>= NST_END).
    for version in [6_u8, 7] {
        let s0 = decode_info(
            shared,
            &WireGameInfo {
                storage: 0,
                ..WireGameInfo::v(version)
            }
            .encode(),
        );
        assert_eq!(
            (s0.server_name.as_slice(), s0.grfconfig.len()),
            (&b"Server730"[..], 4)
        );

        let s2 = decode_info(
            shared,
            &WireGameInfo {
                storage: 2,
                ..WireGameInfo::v(version)
            }
            .encode(),
        );
        assert_eq!(
            (
                s2.gamescript_name.as_slice(),
                s2.grfconfig.len(),
                s2.server_name.as_slice()
            ),
            (&b"Script730"[..], 0, &b""[..])
        );

        let s3 = decode_info(
            shared,
            &WireGameInfo {
                storage: 3,
                ..WireGameInfo::v(version)
            }
            .encode(),
        );
        assert_eq!(
            (s3.gamescript_version, s3.server_name.as_slice()),
            (0, &b""[..])
        );
    }

    // UNNAMED: empty GRF names in storage 1 fall back to `STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN`.
    let unnamed = decode_info(
        shared,
        &WireGameInfo {
            names: false,
            ..WireGameInfo::v(7)
        }
        .encode(),
    );
    // SAFETY: Live owned GRFConfig pointer.
    let missing = unsafe { &*unnamed.grfconfig[1] };
    assert_eq!(missing.status, GRFStatus::GCS_NOT_FOUND);
    // SAFETY: `missing` owns its name.
    assert_eq!(unsafe { missing.get_name().bytes() }, b"<unknown>");
}

fn assert_clamping_and_revision_cases(shared: &crate::services::Services) {
    // LANDSCAPE / LATEST / BACKWARDS / LONG / ENDLESS.
    let landscape = decode_info(
        shared,
        &WireGameInfo {
            landscape: 4,
            ..WireGameInfo::v(7)
        }
        .encode(),
    );
    assert_eq!(landscape.landscape, LandscapeType::Temperate);

    let latest = decode_info(
        shared,
        &WireGameInfo {
            date: 0xFFFF_FFFF,
            start: 0xFFFF_FFFF,
            ..WireGameInfo::v(7)
        }
        .encode(),
    );
    assert_eq!(
        (latest.calendar_date.base(), latest.calendar_start.base()),
        (0, 0)
    );

    let backwards = decode_info(
        shared,
        &WireGameInfo {
            date: 712_000,
            start: 730_000,
            ..WireGameInfo::v(5)
        }
        .encode(),
    );
    assert_eq!(backwards.ticks_playing, 0);

    let (long_name, long_rev) = ([b'n'; 100], [b'r'; 50]);
    let long = decode_info(
        shared,
        &WireGameInfo {
            name: &long_name,
            revision: &long_rev,
            ..WireGameInfo::v(7)
        }
        .encode(),
    );
    assert_eq!(
        (
            long.server_name.len(),
            long.server_revision.len(),
            long.compatibility.version_compatible()
        ),
        (NETWORK_NAME_LENGTH - 1, NETWORK_REVISION_LENGTH - 1, false)
    );

    let mut endless_wire = WireGameInfo {
        name: b"cut",
        ..WireGameInfo::v(7)
    }
    .encode();
    let cut_pos = endless_wire.windows(3).position(|w| w == b"cut").unwrap() + 3;
    endless_wire.truncate(cut_pos);
    let endless = decode_info(shared, &endless_wire);
    assert_eq!(
        (
            endless.server_name.as_slice(),
            endless.server_revision.as_slice(),
            endless.map_width
        ),
        (&b"cut"[..], &b""[..], 0)
    );

    // HASH / FOREIGN / NOHASH revision compatibility checks.
    for (rev, expected) in [
        (&b"20261227-branch-g14ec60f248"[..], true),
        (b"20261227-fixture-g14ec60f249", false),
        (b"15.3", false),
    ] {
        let info = decode_info(
            shared,
            &WireGameInfo {
                revision: rev,
                ..WireGameInfo::v(7)
            }
            .encode(),
        );
        assert_eq!(info.compatibility.version_compatible(), expected);
    }
}

/// Deserializing every protocol version (`V0`–`V8`), `NewGRF` storage mode (`V6/V7 S0/2/3`),
/// clamping, truncation, and revision compatibility case (replaces retired `GAMES` fixture probes).
#[test]
fn deserialize_all_protocol_versions_and_edge_cases() {
    isolate_test!(isolate_test_record);
    let shared = crate::test_kit::leak(crate::services::Services {
        revision: fixture_revision,
        ..crate::test_tables::SHARED
    });
    crate::services_assert::bind_test_services(shared, true);
    crate::language::testing::install_strings(&[(
        crate::table::strings::STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN,
        b"<unknown>".to_vec(),
    )]);

    // Seed `_all_grfs` with one scanned GRF (`GRF_ID` + `KNOWN_MD5`).
    let mut known_grf = GRFConfig::new(NativeVec::from_vec(b"offered.grf".to_vec()));
    known_grf.ident = GRFIdentifier {
        grfid: WireGameInfo::GRF_ID,
        md5sum: WireGameInfo::KNOWN_MD5,
    };
    crate::newgrf_text::add_default_grf_text_to_wrapper(&mut known_grf.name, b"Installed");
    let all = newgrf_config::openttd_rust_all_grfs();
    newgrf_config::insert_grf_config(all, 0, newgrf_config::new_config(known_grf));

    assert_versions_0_to_8(shared);
    assert_storage_and_edge_cases(shared);
    assert_clamping_and_revision_cases(shared);

    newgrf_config::clear_grf_config_list(all);
}
