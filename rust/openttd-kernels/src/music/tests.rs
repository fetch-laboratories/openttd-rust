/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The songs of a music set and the CAT files, which reach a music driver alone. Expectations
//! come from the original `music.cpp`.

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::gfxinit::testing::install_default;
use crate::test_kit::TestDir;

/// A CAT file of `songs`, each a name and data.
fn cat(songs: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut table = Vec::new();
    let mut entries = Vec::new();
    for (name, data) in songs {
        let position = u32::try_from(songs.len() * 8 + entries.len()).unwrap();
        table.extend(position.to_le_bytes());
        table.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
        entries.push(u8::try_from(name.len()).unwrap());
        entries.extend_from_slice(name);
        entries.extend_from_slice(data);
    }
    [table, entries].concat()
}

/// The text with the path separators of the system, as in the files of a set made for it.
fn native(text: &str) -> String {
    text.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// The set of a `.obm` file in the folder `sub`, with `songs` as entries of `[files]`, whose
/// other files are left out, and `rest` as its further groups.
fn music_set(dir: &TestDir, songs: &[(&str, &str)], rest: &str) -> Option<Box<MusicSet>> {
    let mut text = String::from(
        "[metadata]\nname = Set\nshortname = SETS\nversion = 1\ndescription = A set\n[origin]\ndefault = None\n[files]\n",
    );
    for file in MUSIC_FILE_NAMES {
        let song = songs.iter().find(|(name, _)| *name == file);
        text += &song.map_or(format!("{file}\n"), |(_, song)| {
            format!("{file} = {song}\n")
        });
    }
    text += "[md5s]\n";
    for (_, song) in songs {
        text.extend([*song, " = 00000000000000000000000000000000\n"]);
    }
    dir.write("gm/sub/set.obm", native(&(text + rest)).as_bytes());
    let ini = IniLoadFile::from_disk(native("sub/set.obm").as_bytes(), Subdirectory::OLD_GM_DIR);
    let mut set = Box::new(MusicSet::new());
    let filled = set.fill_set_details(&ini, native("sub/").as_bytes(), b"set.obm");
    filled.then_some(set)
}

/// The name, the track number and the MIDI ticks of a song.
fn song(set: &MusicSet, index: usize) -> (String, u8, i32, i32) {
    let song = &set.songinfo[index];
    let name = String::from_utf8(song.songname.to_vec()).unwrap();
    (name, song.tracknr, song.override_start, song.override_end)
}

#[test]
fn songs_are_numbered_named_and_trimmed() {
    install_default();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    for name in ["theme.mid", "a.mid", "deep/b.mid", "c.mid", "d.mid"] {
        dir.write(&format!("gm/sub/{name}"), b"song");
    }
    let songs = [
        ("old_0", "a.mid"),
        ("old_3", "deep/b.mid"),
        ("old_4", "missing.mid"),
        ("new_1", "c.mid"),
        ("ezy_9", "d.mid"),
    ];
    // The path is stripped until a name matches, the shortest name last.
    let rest = "[names]\ntheme.mid = Theme\na.mid = First\nb.mid = Second\nsub/c.mid = Third\nc.mid = Wrong\nd.mid = Fourth\n\
        [timingtrim]\na.mid = 12:345\nb.mid = 1:2:3\nsub/c.mid = 7:4294967295\nc.mid = 1:1\nd.mid = 5\n";
    let set = music_set(&dir, &songs, rest).expect("a complete set");
    assert_eq!(set.num_available, 4);
    assert_eq!(song(&set, 1), ("First".into(), 1, 12, 345));
    assert_eq!(song(&set, 4), ("Second".into(), 2, 0, 0));
    assert_eq!(song(&set, 5), (String::new(), 0, 0, 0));
    assert_eq!(song(&set, 12), ("Third".into(), 3, 7, -1));
    assert_eq!(song(&set, 30), ("Fourth".into(), 4, 0, 0));
    assert_eq!(
        set.songinfo[4].filename.as_slice(),
        native("sub/deep/b.mid").as_bytes()
    );

    // The theme is track 0 and takes no number.
    let with_theme = [&[("theme", "theme.mid")], &songs[..]].concat();
    let set = music_set(&dir, &with_theme, rest).expect("a complete set");
    assert_eq!(set.num_available, 5);
    assert_eq!(song(&set, 0), ("Theme".into(), 0, 0, 0));
    assert_eq!(song(&set, 1).1, 1);

    // A MIDI file without a name refuses the set.
    assert!(music_set(&dir, &songs, "[names]\na.mid = First\n").is_none());
}

#[test]
fn songs_of_a_cat_file_are_named_by_it() {
    install_default();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write(
        "gm/sub/gm.cat",
        &cat(&[(b"One", b"x"), (b"Tw\xffo\x01", b"y")]),
    );
    let songs = [
        ("old_0", "gm.cat"),
        ("old_1", "gm.cat"),
        ("old_2", "gm.cat"),
        ("old_3", "gm.cat"),
    ];
    let rest = "[catindex]\nold_0 = 1\nold_1 = 2\nold_2 = one\nold_3 = 0\n\
        [names]\ngm.cat = Unused\n[timingtrim]\ngm.cat = 3:4\n";
    let set = music_set(&dir, &songs, rest).expect("a complete set");
    // `StrMakeValid` drops a byte that is no UTF-8 and replaces a control character.
    // An index past the end and one that is no number leave a song out, without a number.
    assert_eq!(set.num_available, 2);
    assert_eq!(song(&set, 1), ("Two?".into(), 1, 3, 4));
    assert_eq!(song(&set, 2), (String::new(), 0, 0, 0));
    assert_eq!(song(&set, 3), (String::new(), 0, 0, 0));
    assert_eq!(song(&set, 4), ("One".into(), 2, 3, 4));
    assert_eq!(set.songinfo[1].cat_index, 1);
    assert_eq!(set.songinfo[1].filetype, MusicTrackType::MTT_MPSMIDI);
}

#[test]
fn an_entry_of_a_cat_file_is_read_behind_its_name() {
    install_default();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let long = vec![b'z'; 700];
    dir.write("gm/gm.cat", &cat(&[(b"One", b"first"), (b"", &long)]));
    assert_eq!(get_music_cat_entry_data(b"gm.cat", 0).unwrap(), b"first");
    assert_eq!(get_music_cat_entry_data(b"gm.cat", 1).unwrap(), long);
    assert_eq!(get_music_cat_entry_data(b"gm.cat", 2), None);
    assert_eq!(get_music_cat_entry_data(b"none.cat", 0), None);
}
