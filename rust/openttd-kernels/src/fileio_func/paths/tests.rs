/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the search paths' order and of the folder of a configuration file.

use super::*;
use crate::fileio_func::DO_SCAN_WORKING_DIRECTORY;
use crate::fileio_func::fixture::TestSearchPaths;

/// `_valid_searchpaths` for the given paths, by their text.
#[expect(unsafe_code, reason = "a store to the static of one test's process")]
fn valid(paths: &[(Searchpath, &str)], scan: bool, only_local_path: bool) -> Vec<Searchpath> {
    let _paths = TestSearchPaths::new(&[]);
    // SAFETY: Each test has a process of its own, and one thread of it uses the statics.
    unsafe { *DO_SCAN_WORKING_DIRECTORY.get() = scan };
    for &(sp, path) in paths {
        set_searchpath(sp, path.as_bytes().to_vec());
    }
    fill_valid_search_paths(only_local_path);
    valid_searchpaths().collect()
}

#[test]
fn valid_paths_keep_their_order_and_the_first_of_equal_ones() {
    use Searchpath as Sp;
    let paths = [
        (Sp::SP_WORKING_DIR, "w"),
        (Sp::SP_PERSONAL_DIR, "p"),
        (Sp::SP_BINARY_DIR, "w"),
        (Sp::SP_INSTALLATION_DIR, "i"),
        (Sp::SP_AUTODOWNLOAD_DIR, "a"),
    ];
    let (working, personal, binary) = (Sp::SP_WORKING_DIR, Sp::SP_PERSONAL_DIR, Sp::SP_BINARY_DIR);
    let (installation, autodownload) = (Sp::SP_INSTALLATION_DIR, Sp::SP_AUTODOWNLOAD_DIR);
    assert_eq!(
        valid(&paths, true, false),
        [working, personal, installation, autodownload]
    );
    assert_eq!(valid(&paths, true, true), [working, autodownload]);
    // A working directory that is not scanned gives way to its equal...
    assert_eq!(
        valid(&paths, false, false),
        [personal, binary, installation, autodownload]
    );
    // ... and is first where it has none.
    assert_eq!(valid(&paths[..2], false, false), [working, personal]);
    assert_eq!(valid(&paths[..1], false, true), [working]);
}

/// The answers are those of `weakly_canonical(path).parent_path()` in libstdc++ 13, run over
/// the same folders; `<D>` is the folder of the test.
#[cfg(unix)]
#[test]
fn the_folder_of_a_configuration_file_is_resolved_as_far_as_it_exists() {
    let dir = crate::test_kit::TestDir::new();
    let real = std::fs::canonicalize(dir.path()).expect("the folder");
    let real = real.to_str().expect("text");
    std::fs::create_dir_all(dir.path().join("real/sub")).expect("folders");
    std::os::unix::fs::symlink("real", dir.path().join("link")).expect("a link");
    for (path, expected) in [
        ("none/x.cfg", "none"),
        ("none/../x.cfg", ""),
        ("none/", "none"),
        ("none/a/../b/x.cfg", "none/b"),
        ("none/a/..", "none"),
        ("none/a/../", "none"),
        ("none/..", ""),
        ("none/../..", ""),
        ("none//a//x.cfg", "none/a"),
        ("none/./x.cfg", "none"),
        ("none/../../x.cfg", ".."),
        ("none/.", "none"),
        ("/none/../../x.cfg", "/"),
        ("/none/..", "/"),
        ("/x.cfg", "/"),
        ("/", "/"),
        ("<D>/x.cfg", "<D>"),
        ("<D>/./x.cfg", "<D>"),
        ("<D>/real/", "<D>"),
        ("<D>/real/x.cfg", "<D>/real"),
        ("<D>/link/x.cfg", "<D>/real"),
        ("<D>/link/../x.cfg", "<D>"),
        ("<D>/real/../none/x.cfg", "<D>/none"),
        ("<D>/real/none/../..", "<D>"),
        ("<D>/real/./sub/..", "<D>"),
    ] {
        let name = path.replace("<D>", real);
        let parent = unix::weakly_canonical_parent(std::path::Path::new(&name)).expect("a path");
        let parent = String::from_utf8(parent).expect("text");
        assert_eq!(parent, expected.replace("<D>", real), "{path}");
    }
    std::os::unix::fs::symlink("loop", dir.path().join("loop")).expect("a link");
    let error = unix::weakly_canonical_parent(&dir.path().join("loop/x.cfg"));
    assert_eq!(
        error.expect_err("a link to itself").raw_os_error(),
        Some(libc::ELOOP)
    );
}

/// A failure of this test tells no path.
#[cfg(windows)]
#[test]
fn the_folders_of_windows_are_found() {
    let _paths = TestSearchPaths::new(&[]);
    let own = |path: &std::path::Path| {
        let mut path = crate::stdio::fs2ottd(path.as_os_str());
        crate::fileio_func::append_path_separator(&mut path);
        path
    };
    let cwd = own(&std::env::current_dir().expect("a working folder"));
    let find = |config_file: &[u8], personal_dir: Option<&'static [u8]>| {
        let setup = Setup {
            personal_dir,
            config_file: config_file.to_vec(),
        };
        windows::determine_base_paths(b"folder\\..\\openttd.exe", &setup);
        [
            Searchpath::SP_PERSONAL_DIR,
            Searchpath::SP_AUTODOWNLOAD_PERSONAL_DIR,
            Searchpath::SP_SHARED_DIR,
            Searchpath::SP_WORKING_DIR,
            Searchpath::SP_BINARY_DIR,
        ]
        .map(searchpath)
    };

    let [personal, download, shared, working, binary] = find(b"", Some(b"OpenTTD"));
    assert!(personal.ends_with(b"\\OpenTTD\\"), "the personal folder");
    let expected = [&personal, &b"content_download\\"[..]].concat();
    assert!(download == expected, "the folder for downloads");
    assert!(shared.ends_with(b"\\OpenTTD\\"), "the shared folder");
    assert!(shared != personal, "two folders");
    assert!(working == cwd, "the working folder");
    assert!(binary == cwd, "the program's folder");

    // The folder of a configuration file need not exist.
    let [.., working, _] = find(b"none\\x.cfg", Some(b"OpenTTD"));
    assert!(
        working == [&cwd, &b"none\\"[..]].concat(),
        "the file's folder"
    );
    // The system takes no name that is longer than the buffer.
    let [.., working, binary] = find(&[b'x'; 300], Some(b"OpenTTD"));
    assert!(working.is_empty(), "no folder for a name that is too long");
    assert!(binary == cwd, "the program's folder");

    // Without a personal folder the one for downloads stays as it was.
    let [personal, later, shared, ..] = find(b"", None);
    assert!(personal.is_empty() && shared.is_empty(), "no folders");
    assert!(later == download, "the folder for downloads");
}
