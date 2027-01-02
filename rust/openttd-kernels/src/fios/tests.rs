/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the console and a loaded game do not show of the file lists, against `fios.cpp`.

use super::*;
use crate::fileio_func::fixture::{TestSearchPaths, tar_entry};
use crate::fileio_func::tar;
use crate::screenshot::set_screenshot_format;
use crate::tcp_content_type::ContentType;
use crate::test_kit::{TestDir, leak};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

const LOAD: SaveLoadOperation = SaveLoadOperation::SLO_LOAD;
const SAVE: SaveLoadOperation = SaveLoadOperation::SLO_SAVE;

/// The bytes a service receives for the call.
#[expect(unsafe_code, reason = "the caller's live span")]
fn bytes(span: ByteSpan) -> Vec<u8> {
    // SAFETY: Each entry's caller passes live bytes.
    unsafe { span.bytes() }.to_vec()
}

/// Bind the startup path setup for the test's process.
fn install() {
    // Each title shows its text parameter alone.
    let text = crate::language::testing::code(crate::control_codes::SCC_RAW_STRING_POINTER);
    crate::language::testing::install_strings(
        &[
            STR_JUST_RAW_STRING,
            STR_SAVELOAD_DIRECTORY,
            STR_SAVELOAD_PARENT_DIRECTORY,
        ]
        .map(|id| (id, text.clone())),
    );
    let path_setup = leak(crate::fileio_func::paths::PathSetup {
        personal: ByteSpan::of(b".openttd"),
        shared: ByteSpan::EMPTY,
        global_data: ByteSpan::EMPTY,
    });
    crate::openttd::bind_startup_services_for_test(leak(crate::openttd::StartupServices {
        path_setup,
        ..crate::openttd::StartupServices::TEST_TABLE
    }));
}

/// `path` with the separators of the platform.
fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// The types and titles of the items.
fn titles(items: &[FiosItem]) -> Vec<(FiosType, String)> {
    items
        .iter()
        .map(|item| {
            let title = String::from_utf8(decoded(&item.title)).unwrap();
            (item.r#type, title)
        })
        .collect()
}

/// The list of the kind for the purpose, with directories but without the drives, which are the
/// last items and those of this machine.
fn list(kind: AbstractFileType, fop: SaveLoadOperation) -> Vec<(FiosType, String)> {
    let mut items = FiosItems::new();
    build_file_list(&mut items, kind, fop, true);
    let mut items = titles(&items);
    let drives = items
        .iter()
        .rev()
        .take_while(|item| item.0 == FiosType::FIOS_TYPE_DRIVE)
        .count();
    // Not `assert_eq`: a failure shows nothing of the machine.
    assert!((drives != 0) == cfg!(windows), "only Windows has drives");
    items.truncate(items.len() - drives);
    items
}

/// Set the time of the file that is `seconds` and `nanoseconds` after 1970.
fn set_time(path: &Path, seconds: u64, nanoseconds: u32) {
    let time = UNIX_EPOCH + Duration::new(seconds, nanoseconds);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// The window's lists: for saving, the folder of the kind alone and no file of an old game; town
/// data has titles in the folder of savegames. A picture of a tar counts only where the tar is in
/// a folder of heightmaps.
#[test]
fn the_lists_of_the_window() {
    install();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    for name in [
        "save/a.sav",
        "save/b.sv1",
        "save/.hidden/x",
        "save/.openttd/x",
        "scenario/a.scn",
        "scenario/b.sv0",
        "scenario/more/c.scn",
        "scenario/heightmap/town.json",
        "scenario/heightmap/named.json",
        "scenario/heightmap/other.png",
    ] {
        dir.write(name, b"");
    }
    let parent = (FiosType::FIOS_TYPE_PARENT, "..".to_owned());
    let folder = |name| (FiosType::FIOS_TYPE_DIR, native(name));
    let item = |r#type, title: &str| (r#type, title.to_owned());

    // On Windows the name says nothing of whether a folder is hidden.
    let mut expected = vec![
        parent.clone(),
        folder(".openttd/"),
        item(FiosType::FIOS_TYPE_FILE, "a.sav"),
    ];
    if cfg!(windows) {
        expected.insert(1, folder(".hidden/"));
    }
    assert_eq!(list(AbstractFileType::FT_SAVEGAME, SAVE), expected);
    let scenario = item(FiosType::FIOS_TYPE_SCENARIO, "a.scn");
    let folders = [folder("heightmap/"), folder("more/")];
    assert_eq!(
        list(AbstractFileType::FT_SCENARIO, SAVE),
        [
            &[parent.clone()][..],
            &folders,
            std::slice::from_ref(&scenario)
        ]
        .concat()
    );
    // Loading looks in the folders below too.
    let mut items = list(AbstractFileType::FT_SCENARIO, LOAD);
    items[3..6].sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        items[3..],
        [
            item(
                FiosType::FIOS_TYPE_OLD_SCENARIO,
                "(broken) Unable to read file"
            ),
            scenario,
            item(FiosType::FIOS_TYPE_SCENARIO, "c.scn"),
        ]
    );

    // The game puts the folder of savegames in front of the full path of the file, which Windows
    // cannot open; there the title beside the file is what it finds.
    if cfg!(unix) {
        let full = dir.path().join("scenario/heightmap/named.json.title");
        dir.write("scenario/heightmap/named.json.title", b"Beside the file");
        dir.write(&format!("save{}", full.display()), b"Named town");
    } else {
        dir.write("scenario/heightmap/named.json.title", b"Named town");
    }
    let mut items = list(AbstractFileType::FT_TOWN_DATA, LOAD);
    items[1..3].sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        items,
        [
            parent.clone(),
            item(FiosType::FIOS_TYPE_JSON, "Named town"),
            item(FiosType::FIOS_TYPE_JSON, "town.json"),
        ]
    );
    assert_eq!(list(AbstractFileType::FT_TOWN_DATA, SAVE), [parent]);

    let picture = tar_entry("dir/map.bmp", b'0', b"");
    for (folder, tar, r#type) in [
        ("scenario/heightmap/", "in.tar", FiosType::FIOS_TYPE_BMP),
        ("scenario/", "out.tar", FiosType::FIOS_TYPE_INVALID),
    ] {
        let path = dir.write(&native(&format!("{folder}{tar}")), &picture);
        assert!(tar::add_file(Subdirectory::SCENARIO_DIR, &path));
        // The list has a file by the name of its tar, without the folder.
        let name = native(&format!("{tar}/dir/map.bmp"));
        let found = fios_get_heightmap_list_callback(LOAD, name.as_bytes(), b".BMP");
        assert_eq!(found.0, r#type);
    }
}

/// A range sorts by name or by date in both directions, equal times by title, and leaves the items
/// around it alone; every item stays in the memory of the list.
#[test]
fn a_range_sorts_in_place() {
    install();
    let mut items = FiosItems::new();
    for (r#type, mtime, title) in [
        (FiosType::FIOS_TYPE_PARENT, 0, ".."),
        (FiosType::FIOS_TYPE_FILE, -5, "save 10"),
        (FiosType::FIOS_TYPE_FILE, -9_000_000_000, "save 3"),
        (FiosType::FIOS_TYPE_FILE, -5, "Save 2"),
        (FiosType::FIOS_TYPE_FILE, 0, "save 1"),
        (FiosType::FIOS_TYPE_DRIVE, 0, "A:"),
    ] {
        items.push(FiosItem {
            r#type,
            mtime,
            title: encoded(STR_JUST_RAW_STRING, title.as_bytes()),
            name: Vec::new(),
        });
    }
    let memory = items.as_slice().as_ptr();
    let date = SortingBits::SORT_BY_DATE;
    let name = SortingBits::SORT_BY_NAME;
    let descending = SortingBits::SORT_DESCENDING;
    // The names compare as text here, since the test has no collation with numbers. Windows has
    // one, also before a language names its locale.
    let (by_date, by_name) = if cfg!(windows) {
        (
            ["save 3", "Save 2", "save 10", "save 1"],
            ["save 1", "Save 2", "save 3", "save 10"],
        )
    } else {
        (
            ["save 3", "save 10", "Save 2", "save 1"],
            ["save 1", "save 10", "Save 2", "save 3"],
        )
    };
    let reversed = |mut titles: [&'static str; 4]| {
        titles.reverse();
        titles
    };
    for (order, expected) in [
        (date, by_date),
        (date | descending, reversed(by_date)),
        (name, by_name),
        (name | descending, reversed(by_name)),
    ] {
        sort_items(&mut items[1..5], order);
        let all: Vec<String> = titles(&items).into_iter().map(|(_, title)| title).collect();
        assert_eq!(all[1..5], expected);
        assert_eq!((&*all[0], &*all[5]), ("..", "A:"));
    }
    assert_eq!(items.as_slice().as_ptr(), memory);
}

/// The current path after browsing to the item, and whether the original says it changed.
fn browse(from: &str, detailed: DetailedFileType, name: &str) -> (bool, String) {
    let set = DetailedFileType::DFT_FIOS_DIRECT;
    assert!(fios_browse_to(set, native(from).as_bytes()));
    let changed = fios_browse_to(detailed, name.as_bytes());
    let path = String::from_utf8(fios_get_current_path()).unwrap();
    (changed, path.replace(std::path::MAIN_SEPARATOR, "/"))
}

/// Browsing to each type of item, of which an invalid one and, but on Windows, a drive change
/// nothing and still say so.
#[test]
fn browsing_follows_the_type_of_the_item() {
    install();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    select_fios_path(Browser::Savegame, Subdirectory::SAVE_DIR);

    let to = |changed, path: &str| (changed, path.to_owned());
    let parent = DetailedFileType::DFT_FIOS_PARENT;
    assert_eq!(browse("/a/b/", parent, ".."), to(true, "/a/"));
    assert_eq!(browse("/a/", parent, ".."), to(true, "/"));
    assert_eq!(browse("/", parent, ".."), to(true, "/"));
    assert_eq!(browse("a", parent, ".."), to(true, "a"));
    assert_eq!(
        browse("/a/", DetailedFileType::DFT_FIOS_DIR, "c"),
        to(true, "/a/c/")
    );
    assert_eq!(
        browse("/a/", DetailedFileType::DFT_FIOS_DIRECT, "c"),
        to(true, "c")
    );
    let invalid = DetailedFileType::DFT_INVALID;
    assert_eq!(browse("/a/", invalid, "c"), to(true, "/a/"));
    let file = DetailedFileType::DFT_GAME_FILE;
    assert_eq!(browse("/a/", file, "c"), to(false, "/a/"));
    let drive = if cfg!(windows) { "D:/" } else { "/a/" };
    assert_eq!(
        browse("/a/", DetailedFileType::DFT_FIOS_DRIVE, "D:"),
        to(true, drive)
    );
}

/// A name before any list was built starts with a separator; an extension that is there in any
/// case is not added again, and what follows another dot is none.
#[test]
fn a_file_name_gets_its_extension_once() {
    install();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let made = |name: Vec<u8>, expected: &str| {
        assert_eq!(String::from_utf8(name).unwrap(), native(expected));
    };
    made(fios_make_savegame_name(b"a"), "/a.sav");
    select_fios_path(Browser::Savegame, Subdirectory::SAVE_DIR);
    let set = DetailedFileType::DFT_FIOS_DIRECT;
    assert!(fios_browse_to(set, native("/s/").as_bytes()));
    made(fios_make_savegame_name(b"a.SAV"), "/s/a.SAV");
    made(fios_make_savegame_name(b"a.b"), "/s/a.b.sav");
    set_screenshot_format(b"bmp");
    made(fios_make_heightmap_name(b"a.Bmp"), "/s/a.Bmp");
    made(fios_make_heightmap_name(b"a"), "/s/a.bmp");
    crate::session::set_game_mode(GameMode::GM_EDITOR);
    made(fios_make_savegame_name(b"a.sav"), "/s/a.sav.scn");
}

/// A time counts whole milliseconds from the epoch of the platform's C++ library, cut towards it.
#[test]
fn a_time_counts_from_the_epoch_of_the_library() {
    let dir = TestDir::new();
    dir.write("a", b"");
    let path = dir.path().join("a");
    // 2001-09-09 01:46:40 UTC, and 1.5 ms and 1.0001 ms later.
    let whole = if cfg!(windows) {
        12_644_473_600_000
    } else {
        -5_437_664_000_000
    };
    for (nanoseconds, later) in [(0, 0), (1_500_000, 1), (1_000_100, 1), (999_999_900, 999)] {
        set_time(&path, 1_000_000_000, nanoseconds);
        let cut = i64::from(!cfg!(windows) && nanoseconds % 1_000_000 != 0);
        assert_eq!(
            last_write_time(&std::fs::metadata(&path).unwrap()),
            Some(whole + later + cut),
            "{nanoseconds}"
        );
    }

    // A file that is not there has the time 0.
    install();
    let mut items = FiosItems::new();
    let found = |_: SaveLoadOperation, _: &[u8], _: &[u8]| (FiosType::FIOS_TYPE_FILE, Vec::new());
    let mut scanner = FiosFileScanner {
        fop: LOAD,
        callback_proc: found,
        file_list: &mut items,
    };
    for _ in 0..2 {
        let _ = scanner.add_file(Subdirectory::NO_DIRECTORY, &dir.name("none.sav"), 0, b"");
    }
    let times: Vec<i64> = items.iter().map(|item| item.mtime).collect();
    assert_eq!(times, [0], "a path is in the list once");
}

/// The number that continues after the files of `names`, from the oldest to the newest.
fn numbered(names: &[&str]) -> i32 {
    let dir = TestDir::new();
    let folder = dir.path().join("save").join("autosave");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, seconds) in names.iter().zip(1_000_000_000..) {
        std::fs::write(folder.join(name), b"").unwrap();
        set_time(&folder.join(name), seconds, 0);
    }
    let mut autosave_path = fs2ottd(folder.as_os_str());
    autosave_path.push(PATHSEPCHAR);
    FiosNumberedSaveName::in_directory(&autosave_path, b"autosave").number
}

/// The newest file with the prefix gives the number, read as `std::from_chars` reads an `int`; the
/// next name counts on and starts again at the maximum.
#[test]
fn a_numbered_name_continues_after_the_newest_file() {
    install();
    assert_eq!(numbered(&[]), -1);
    assert_eq!(numbered(&["autosave9.sav", "autosave4.sav"]), 4);
    let others = ["autosave4.SAV", "netsave7.sav", "autosave8.sav.bak"];
    assert_eq!(numbered(&others), 4);
    assert_eq!(numbered(&["autosave-12.sav"]), -12);
    assert_eq!(numbered(&["autosave12x.sav"]), 12);
    assert_eq!(numbered(&["autosave.sav"]), -1);
    assert_eq!(numbered(&["autosave+1.sav"]), -1);
    assert_eq!(numbered(&["autosave2147483647.sav"]), i32::MAX);
    assert_eq!(numbered(&["autosave2147483648.sav"]), -1);

    let mut name = FiosNumberedSaveName {
        prefix: b"netsave".to_vec(),
        number: -1,
    };
    let names: Vec<_> = (0..4).map(|_| name.filename(3)).collect();
    let expected: [&[u8]; 4] = [
        b"netsave0.sav",
        b"netsave1.sav",
        b"netsave2.sav",
        b"netsave0.sav",
    ];
    assert_eq!(names, expected);
    assert_eq!(name.extension(), b"-netsave.sav");
}

/// An ID is read as `fscanf` reads `%u` into 32 bits.
#[test]
fn an_id_is_read_as_scanf_reads_it() {
    let dir = TestDir::new();
    for (text, id) in [
        ("12", Some(12)),
        (" \t\r\n\x0b\x0c34 5", Some(34)),
        ("+6x", Some(6)),
        ("-1", Some(4_294_967_295)),
        ("4294967297", Some(1)),
        ("18446744073709551615", Some(4_294_967_295)),
        ("-18446744073709551615", Some(1)),
        ("18446744073709551616", Some(4_294_967_295)),
        ("-18446744073709551616", Some(4_294_967_295)),
        ("99999999999999999999999", Some(4_294_967_295)),
        ("- 1", None),
        ("x1", None),
        ("-", None),
        ("", None),
    ] {
        let name = dir.write("id", text.as_bytes());
        let mut f = FileHandle::open(&name, b"r").unwrap();
        assert_eq!(scan_unsigned(&mut f), id, "{text:?}");
    }
}

/// A rescan adds the new scenarios and keeps one whose file is gone; the first match wins.
#[test]
fn a_rescan_keeps_the_scenarios() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let content = |unique_id, md5sum| ContentInfo {
        r#type: ContentType::CONTENT_TYPE_SCENARIO.to_underlying(),
        id: 1,
        filesize: 1,
        unique_id,
        md5sum,
        ..ContentInfo::default()
    };
    let found = |ci: &ContentInfo, md5sum| find_scenario(ci, md5sum).map(bytes);

    let first = dir.write(&native("scenario/a.scn.id"), b"7");
    dir.write("scenario/a.scn", b"abc");
    dir.write("scenario/alone.scn.id", b"8");
    // The checksum of "abc" (RFC 1321).
    let abc = 0x9001_5098_3cd2_4fb0_d696_3f7d_28e1_7f72_u128.to_be_bytes();
    assert_eq!(found(&content(7, [0; 16]), false), Some(first.clone()));
    assert_eq!(found(&content(7, [0; 16]), true), None);
    assert_eq!(found(&content(0, abc), true), Some(first.clone()));
    assert_eq!(found(&content(8, [0; 16]), false), None);

    std::fs::remove_file(ottd2fs(&first)).unwrap();
    let second = dir.write(&native("scenario/b.scn.id"), b"7");
    dir.write("scenario/b.scn", b"other");
    let third = dir.write(&native("scenario/c.scn.id"), b"9");
    dir.write("scenario/c.scn", b"abc");
    assert_eq!(found(&content(9, [0; 16]), false), None);
    scan_scenarios(true);
    assert_eq!(found(&content(9, [0; 16]), false), Some(third));
    assert_eq!(found(&content(7, [0; 16]), false), Some(first.clone()));
    assert_eq!(found(&content(0, abc), true), Some(first));
    // The checksum of "other", by `md5sum`.
    let other = 0x795f_3202_b17c_b6bc_3d4b_771d_8c6c_9eaf_u128.to_be_bytes();
    assert_eq!(found(&content(0, other), true), Some(second));
}

/// What the system says of this machine's folders, without a value in a failure.
#[test]
fn the_system_knows_its_root_and_its_free_space() {
    let (root, folder): (&[u8], &[u8]) = if cfg!(windows) {
        (b"C:\\", b"C:\\a")
    } else {
        (b"/", b"/a")
    };
    assert!(system::fios_is_root(root));
    assert!(!system::fios_is_root(folder));
    let dir = TestDir::new();
    let path = fs2ottd(dir.path().as_os_str());
    assert!(system::fios_get_disk_free_space(&path).is_some());
    let missing = fs2ottd(dir.path().join("missing").as_os_str());
    assert!(system::fios_get_disk_free_space(&missing).is_none());
}
