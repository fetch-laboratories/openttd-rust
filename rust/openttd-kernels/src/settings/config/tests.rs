/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of a save and a load of the four files, of the presets, and of the configurations that a
//! list leaves out.

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::gfxinit::testing::{record, take, text as text_of};
use crate::newgrf_config::tests::LIVE_CONFIGS;
use crate::rev::RevisionVariables;
use crate::script_config::tests::registry;
use crate::script_info::ScriptInfoKind;
use crate::settings_table::{SERVICES, Services};
use crate::stdio::ottd2fs;
use crate::test_kit::{TestDir, leak};
use crate::window_openers::{Openers, openttd_rust_window_openers_bind};
use std::sync::atomic::Ordering;

extern "C" fn revision() -> *const RevisionVariables {
    std::ptr::from_ref(leak(RevisionVariables {
        build_date: crate::services::ByteSpan::EMPTY,
        content_version: crate::services::ByteSpan::EMPTY,
        newgrf_version: 0x1F38_0000,
        revision: ByteSpan::of(b"a test"),
        revision_hash: ByteSpan::of(b""),
        revision_modified: 0,
        revision_tagged: 0,
    }))
}
extern "C" fn session() -> &'static crate::session::Services {
    leak(crate::session::Services {
        ..crate::test_tables::SESSION
    })
}
extern "C" fn read(_: *const IniLoadFile) {}
extern "C" fn write(_: *mut IniLoadFile) {}
/// `ScheduleErrorMessage` and `ShowFirstError` join the calls that `gfxinit::testing` records.
extern "C" fn schedule(_: ByteSpan, detailed_msg: ByteSpan, is_critical: bool) {
    assert!(!is_critical);
    record(format!("schedule {}", text_of(detailed_msg)));
}
extern "C" fn show_first_error() {
    record("show the first error");
}

/// Bind what a load and a save reach, and place the four files in `dir`.
#[expect(unsafe_code, reason = "names the files of the test's process")]
fn install(dir: &TestDir) {
    crate::gfxinit::testing::install_default();
    crate::news_func::testing::take();
    crate::window_func::testing::bind();
    // SAFETY: The table is leaked.
    unsafe {
        openttd_rust_window_openers_bind(leak(Openers {
            show_first_error,
            ..Openers::TEST_TABLE
        }));
    }
    for kind in [ScriptInfoKind::AI_INFO, ScriptInfoKind::GAME_INFO] {
        registry(kind, &[]);
    }
    SERVICES.exchange(leak(Services {
        badge_class_load_config: read,
        badge_class_save_config: write,
        picker_load_config: read,
        picker_save_config: write,
        schedule_error_message: schedule,
        session,
        shared: leak(crate::services::Services {
            revision,
            ..crate::test_tables::SHARED
        }),
        ..Services::TEST_TABLE
    }));
    for (file, name) in [
        (&CONFIG_FILE, "openttd.cfg"),
        (&PRIVATE_FILE, "private.cfg"),
        (&SECRETS_FILE, "secrets.cfg"),
        (&FAVS_FILE, "favs.cfg"),
    ] {
        // SAFETY: The test's one thread.
        unsafe { *file.get() = NativeVec::from_vec(dir.name(name)) };
    }
}

/// The text of a file, with the line ends of the system.
fn contents(dir: &TestDir, name: &str) -> String {
    let bytes = std::fs::read(ottd2fs(&dir.name(name))).expect("the file");
    String::from_utf8(bytes).expect("text")
}

/// A private and a secret setting go to their own files only, each file gets the version, and a
/// load reads each setting from its file.
#[test]
fn a_save_writes_four_files_that_a_load_reads() {
    let dir = TestDir::new();
    install(&dir);
    // Without a search path no file is opened.
    let _paths = TestSearchPaths::new(&[&dir]);
    let network = &settings_client().network;
    let (name, password) = (&network.client_name, &network.server_password);
    name.set(NativeVec::from_vec(b"Somebody".to_vec()));
    password.set(NativeVec::from_vec(b"made up".to_vec()));
    save_to_config();

    let line_end = if cfg!(windows) { "\r\n" } else { "\n" };
    let files = ["openttd.cfg", "private.cfg", "secrets.cfg", "favs.cfg"];
    for (file, holds_name, holds_password) in [
        (files[0], false, false),
        (files[1], true, false),
        (files[2], false, true),
        (files[3], false, false),
    ] {
        let text = contents(&dir, file);
        let holds = |line: &str| text.contains(&[line_end, line, line_end].concat());
        assert!(holds("ini_version = 7"), "{file}");
        assert!(holds("version_number = 1F380000"), "{file}");
        assert_eq!(holds("client_name = Somebody"), holds_name, "{file}");
        assert_eq!(holds("server_password = made up"), holds_password, "{file}");
        let win32 = cfg!(windows) && file == files[0];
        assert_eq!(holds("[win32]"), win32, "{file}");
    }

    name.set(NativeVec::new());
    password.set(NativeVec::new());
    load_from_config(false);
    assert_eq!(*name.take(), *b"Somebody");
    assert_eq!(*password.take(), *b"made up");
}

/// A load queues the errors of the settings in their order, and then shows the first one, unless
/// an error window is open already.
#[test]
fn a_load_shows_the_first_queued_error_unless_one_is_open() {
    let dir = TestDir::new();
    install(&dir);
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write(
        "openttd.cfg",
        b"[gui]\nautosave_interval = many\n[music]\ncustom_1 = 1,2,3\n",
    );
    let name = |name: &str| {
        let name = StringParameterData::String(name.as_bytes());
        let list = get_encoded_string(STR_CONFIG_ERROR_ARRAY, &[name]);
        format!("schedule {}", text_of(list.span()))
    };
    let error_window = (WindowClass::WC_ERRMSG, WindowNumber::from_base(0));
    for (open, shown) in [(None, 1), (Some(error_window), 0)] {
        crate::window_func::testing::set_open(open);
        take();
        load_from_config(false);
        let calls = take();
        assert_eq!(calls.len(), 2 + shown, "{calls:?}");
        assert!(calls[0].contains("autosave_interval"), "{calls:?}");
        assert_eq!(calls[1], name("music.custom_1"));
        assert_eq!(calls[2..], ["show the first error"][..shown]);
    }
}

/// The names of the presets.
fn presets() -> Vec<String> {
    let mut names = Vec::new();
    get_grf_preset_list(|name| names.push(String::from_utf8(name.to_vec()).expect("text")));
    names
}

/// The number of configurations in a list, which is freed.
fn count_and_free(mut list: GRFConfigList) -> usize {
    let count = list.len();
    newgrf_config::clear_grf_config_list(&raw mut list);
    count
}

/// A `NewGRF` of the second container whose only action names it.
fn grf(grfid: &[u8]) -> Vec<u8> {
    let action8 = [b"\x08\x08", grfid, b"Name\0Info\0"].concat();
    let size = u32::try_from(action8.len()).expect("a short action");
    let sprite = |length: u32, bytes: &[u8]| [&length.to_le_bytes()[..], b"\xFF", bytes].concat();
    let data = [
        sprite(4, &1_u32.to_le_bytes()),
        sprite(size, &action8),
        vec![0; 4],
    ]
    .concat();
    let length = u32::try_from(data.len() + 1).expect("a short file");
    let head = [
        b"\x00\x00GRF\x82\r\n\x1a\n",
        &length.to_le_bytes()[..],
        b"\x00",
    ]
    .concat();
    [head, data, vec![0; 4]].concat()
}

/// A preset is saved, listed, loaded and deleted. `RemoveGroup` compares the start of a name, so
/// that deleting "a" deletes "ab" too.
#[test]
fn deleting_a_preset_deletes_those_whose_names_it_starts() {
    let dir = TestDir::new();
    install(&dir);
    dir.write("newgrf/one.grf", &grf(b"ONE1"));
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("openttd.cfg", b"[preset-a]\none.grf = 1 2\n");
    let mut list = load_grf_preset_from_config(b"a");
    assert_eq!(list.len(), 1);
    for name in ["ab", "b"] {
        save_grf_preset_to_config(name.as_bytes(), &raw const list);
    }
    newgrf_config::clear_grf_config_list(&raw mut list);
    assert_eq!(presets(), ["a", "ab", "b"]);
    assert!(contents(&dir, "openttd.cfg").contains("|one.grf = 1 2"));
    assert_eq!(count_and_free(load_grf_preset_from_config(b"ab")), 1);
    assert_eq!(count_and_free(load_grf_preset_from_config(b"c")), 0);
    delete_grf_preset_from_config(b"a");
    assert_eq!(presets(), ["b"]);
}

/// Every configuration that a list leaves out is freed once: one of a missing file, a second one
/// of the same `NewGRF`, and the one over the limit.
#[test]
fn a_configuration_that_a_list_leaves_out_is_freed_once() {
    let dir = TestDir::new();
    install(&dir);
    let mut group = vec![String::from("[newgrf]\nmissing.grf =\n")];
    for number in 0..=NETWORK_MAX_GRF_COUNT {
        dir.write(
            &format!("newgrf/{number}.grf"),
            &grf(format!("N{number:03}").as_bytes()),
        );
        group.push(format!("{number}.grf =\n"));
        if number == 0 {
            dir.write("newgrf/again.grf", &grf(b"N000"));
            group.push("again.grf =\n".into());
        }
    }
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("openttd.cfg", group.concat().as_bytes());
    let ini = config_ini_file(&file_name(&CONFIG_FILE));
    let before = LIVE_CONFIGS.load(Ordering::Relaxed);
    let list = grf_load_config(&ini, b"newgrf", false);
    assert_eq!(list.len(), NETWORK_MAX_GRF_COUNT as usize);
    assert_eq!(LIVE_CONFIGS.load(Ordering::Relaxed) - before, list.len());
    count_and_free(list);
    assert_eq!(LIVE_CONFIGS.load(Ordering::Relaxed), before);
}
