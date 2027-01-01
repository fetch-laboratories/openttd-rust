//! The list and config bodies no scenario reaches, with expectations from the original
//! `newgrf_config.cpp`.
//!
//! Each test fills the process-wide lists it uses and empties them again before it returns.
use super::*;
use crate::newgrf_text_type::GRFText;
use crate::window_func::testing::{Effect, take};

/// The configs that [`new_config`] made and [`delete_config`] did not free yet.
pub(crate) static LIVE_CONFIGS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// A config of `grfid` whose checksum is `md5` repeated, at `version`.
fn config(grfid: u32, md5: u8, version: u32) -> GRFConfig {
    let mut c = GRFConfig::new(NativeVec::from_vec(
        format!("{grfid:08X}-{md5}.grf").into_bytes(),
    ));
    c.ident = GRFIdentifier {
        grfid,
        md5sum: [md5; crate::md5::MD5_HASH_BYTES],
    };
    c.version = version;
    c
}

/// `list.push_back(std::make_unique<GRFConfig>(c))`.
fn push(list: *mut GRFConfigList, c: GRFConfig) -> *mut GRFConfig {
    let c = new_config(c);
    edit_list(list, |list| list.push(c));
    c
}

/// The configs of a list, by reference, for reading once no body runs.
#[expect(unsafe_code, reason = "the test's live configs")]
fn configs<'a>(list: *const GRFConfigList) -> Vec<&'a GRFConfig> {
    // SAFETY: The process runs one test; the configs live until the list is cleared, after the
    // references' last use.
    (0..list_len(list))
        .map(|i| unsafe { &*list_at(list, i) })
        .collect()
}

/// Empty every list the tests fill.
fn clear_lists() {
    for list in [
        ALL_GRFS.get(),
        GRFCONFIG.get(),
        GRFCONFIG_NEWGAME.get(),
        GRFCONFIG_STATIC.get(),
    ] {
        clear_grf_config_list(list);
    }
}

/// A text list holding `text` in language 0x7F.
#[expect(unsafe_code, reason = "the wrapper's own new list")]
fn texts(text: &[u8]) -> GRFTextWrapper {
    let mut wrapper = GRFTextWrapper::new();
    let list = wrapper.make_list();
    let text = GRFText {
        langid: 0x7F,
        text: NativeVec::from_vec(text.to_vec()),
    };
    // SAFETY: The list was just made and nothing else holds it.
    unsafe { (*list).push(text) };
    wrapper
}

#[test]
fn find_grf_config_ranks_by_mode() {
    const G: u32 = 0x0102_0304;
    let all = ALL_GRFS.get();
    // The first config of the GRF ID is invalid and the newest.
    let mut invalid = config(G, 1, 5);
    invalid.flags.set(GRFConfigFlag::Invalid);
    let invalid = push(all, invalid);
    let older = push(all, config(G, 2, 3));
    let newer = push(all, config(G, 3, 4));
    // A tie in version keeps the first.
    push(all, config(G, 4, 4));
    push(all, config(G + 1, 5, 9));

    let exact = |md5: u8| find_grf_config(G, FindGRFConfigMode::FGCM_EXACT, Some(&[md5; 16]), 0);
    assert_eq!(exact(1), invalid.cast_const());
    assert_eq!(exact(2), older.cast_const());
    assert!(exact(9).is_null());
    assert_eq!(
        find_grf_config(G, FindGRFConfigMode::FGCM_ANY, None, 0),
        invalid.cast_const()
    );
    assert_eq!(
        find_grf_config(G, FindGRFConfigMode::FGCM_NEWEST, None, 0),
        invalid.cast_const()
    );
    assert_eq!(
        find_grf_config(G, FindGRFConfigMode::FGCM_NEWEST_VALID, None, 0),
        newer.cast_const()
    );
    // Compatible with version 3: both valid configs are, and the newest wins; with version 4
    // only the one at 4 (and its tie) is, since `min_loadable_version` is 0.
    assert_eq!(
        find_grf_config(G, FindGRFConfigMode::FGCM_COMPATIBLE, None, 3),
        newer.cast_const()
    );
    assert_eq!(
        find_grf_config(G, FindGRFConfigMode::FGCM_COMPATIBLE, None, 4),
        newer.cast_const()
    );
    assert!(find_grf_config(G, FindGRFConfigMode::FGCM_COMPATIBLE, None, 5).is_null());
    assert!(find_grf_config(G + 2, FindGRFConfigMode::FGCM_NEWEST, None, 0).is_null());
    clear_lists();
}

#[test]
fn is_good_grf_config_list_copies_the_scanned_config() {
    let all = ALL_GRFS.get();
    // Scanned: an exact match; an invalid exact match beside a compatible one; one config for
    // the compatible-only and Copy cases.
    let mut exact = config(1, 1, 7);
    exact.min_loadable_version = 2;
    exact.name = texts(b"exact name");
    exact.info = texts(b"exact info");
    exact.num_valid_params = 3;
    exact.has_param_defaults = true;
    exact.param_info.push(OptionalGRFParameterInfo {
        has_value: true,
        value: GRFParameterInfo::new(0),
    });
    push(all, exact);
    let mut invalid = config(2, 2, 9);
    invalid.flags.set(GRFConfigFlag::Invalid);
    push(all, invalid);
    let mut compatible = config(2, 3, 8);
    compatible.min_loadable_version = 1;
    compatible.name = texts(b"compatible name");
    push(all, compatible);
    push(all, config(4, 4, 1));

    let list = GRFCONFIG_NEWGAME.get();
    // 0: the exact match, with its own errors, url, flags, status and parameters left alone.
    let mut c = config(1, 1, 0);
    c.errors.push(GRFError::new(
        StringID::from_base(1),
        2,
        StringID::from_base(3),
    ));
    c.url = texts(b"own url");
    c.status = GRFStatus::GCS_ACTIVATED;
    c.param.push(42);
    push(list, c);
    // 1: the invalid exact match goes to the compatible search, and is marked Compatible.
    push(list, config(2, 2, 5));
    // 2: compatible again on a config already marked, whose original checksum stays.
    let mut c = config(2, 7, 5);
    c.flags.set(GRFConfigFlag::Compatible);
    c.original_md5sum = [6; 16];
    push(list, c);
    // 3: no match at all.
    push(list, config(3, 3, 0));
    // 4: a compatible match after the miss; the result stays not found.
    push(list, config(2, 8, 3));
    // 5: a Copy config takes nothing.
    let mut c = config(4, 9, 0);
    c.flags.set(GRFConfigFlag::Copy);
    push(list, c);

    assert_eq!(
        is_good_grf_config_list(list),
        GRFListCompatibility::GLC_NOT_FOUND
    );
    let result = configs(list);
    let get_name = |c: &GRFConfig| text_of(&c.name);
    let get_info = |c: &GRFConfig| text_of(&c.info);

    let c = result[0];
    assert_eq!(c.filename.as_slice(), b"00000001-1.grf");
    assert_eq!(get_name(c).as_deref(), Some(&b"exact name"[..]));
    // `info` is assigned from the found config's name.
    assert_eq!(get_info(c).as_deref(), Some(&b"exact name"[..]));
    assert!(c.errors.is_empty());
    assert_eq!(
        (c.version, c.min_loadable_version, c.num_valid_params),
        (7, 2, 3)
    );
    assert!(c.has_param_defaults && c.param_info.len() == 1);
    assert_eq!(text_of(&c.url), Some(b"own url".to_vec()));
    assert_eq!(
        (c.status, c.flags, c.param.as_slice()),
        (GRFStatus::GCS_ACTIVATED, GRFConfigFlags::EMPTY, &[42][..])
    );

    let c = result[1];
    assert!(c.flags.test(GRFConfigFlag::Compatible));
    assert_eq!(c.original_md5sum, [2; 16]);
    assert_eq!(c.ident.md5sum, [3; 16]);
    assert_eq!(c.filename.as_slice(), b"00000002-3.grf");
    assert_eq!(get_name(c).as_deref(), Some(&b"compatible name"[..]));
    assert_eq!((c.version, c.min_loadable_version), (8, 1));

    let c = result[2];
    assert_eq!(c.original_md5sum, [6; 16]);
    assert_eq!(c.ident.md5sum, [3; 16]);

    let c = result[3];
    assert_eq!(c.status, GRFStatus::GCS_NOT_FOUND);
    assert_eq!(c.filename.as_slice(), b"00000003-3.grf");

    assert!(result[4].flags.test(GRFConfigFlag::Compatible));

    let c = result[5];
    assert_eq!(c.filename.as_slice(), b"00000004-9.grf");
    assert_eq!(c.ident.md5sum, [9; 16]);
    assert_eq!(c.status, GRFStatus::GCS_UNKNOWN);

    clear_lists();
}

#[test]
fn is_good_grf_config_list_ranks_the_outcomes() {
    push(ALL_GRFS.get(), config(1, 1, 7));
    let mut compatible = config(2, 3, 8);
    compatible.min_loadable_version = 1;
    push(ALL_GRFS.get(), compatible);
    let list = GRFCONFIG_NEWGAME.get();
    // The exact match alone is all good; a compatible one is compatible.
    push(list, config(1, 1, 0));
    assert_eq!(
        is_good_grf_config_list(list),
        GRFListCompatibility::GLC_ALL_GOOD
    );
    push(list, config(2, 2, 5));
    assert_eq!(
        is_good_grf_config_list(list),
        GRFListCompatibility::GLC_COMPATIBLE
    );
    clear_lists();
}

#[test]
fn list_functions_copy_append_and_reset() {
    let grfids = |list| {
        configs(list)
            .iter()
            .map(|c| c.ident.grfid)
            .collect::<Vec<_>>()
    };
    let newgame = GRFCONFIG_NEWGAME.get();
    push(newgame, config(1, 1, 0));
    let mut copied = config(2, 2, 0);
    copied.flags.set(GRFConfigFlag::Copy);
    push(newgame, copied);
    push(newgame, config(3, 3, 0));

    // Each copy is a new config, with Copy reset and InitOnly set as asked.
    let mut dst = GRFConfigList::new();
    push(&raw mut dst, config(9, 9, 0));
    copy_grf_config_list(&raw mut dst, newgame, true);
    assert_eq!(grfids(&raw const dst), [1, 2, 3]);
    assert!(
        configs(&raw const dst)
            .iter()
            .all(|c| c.flags.test(GRFConfigFlag::InitOnly) && !c.flags.test(GRFConfigFlag::Copy))
    );
    assert_ne!(list_at(&raw const dst, 0), list_at(newgame, 0));
    copy_grf_config_list(&raw mut dst, newgame, false);
    assert!(
        configs(&raw const dst)
            .iter()
            .all(|c| !c.flags.test(GRFConfigFlag::InitOnly))
    );

    // A static duplicate of the second config is dropped; the static one after stays.
    push(GRFCONFIG_STATIC.get(), config(2, 7, 0));
    push(GRFCONFIG_STATIC.get(), config(4, 4, 0));
    append_static_grf_configs(&raw mut dst);
    assert_eq!(grfids(&raw const dst), [1, 2, 3, 4]);
    assert_eq!(configs(&raw const dst)[1].ident.md5sum, [2; 16]);

    // Appending a duplicate drops the appended one.
    append_to_grf_config_list(&raw mut dst, new_config(config(3, 8, 0)));
    assert_eq!(grfids(&raw const dst), [1, 2, 3, 4]);
    assert_eq!(configs(&raw const dst)[2].ident.md5sum, [3; 16]);
    clear_grf_config_list(&raw mut dst);
    drop(dst);

    // Reset to the new-game list, InitOnly unless the defaults are asked for.
    reset_grf_config(false);
    assert_eq!(grfids(GRFCONFIG.get()), [1, 2, 3, 4]);
    assert!(
        configs(GRFCONFIG.get())[0]
            .flags
            .test(GRFConfigFlag::InitOnly)
    );
    assert!(
        !configs(GRFCONFIG.get())[3]
            .flags
            .test(GRFConfigFlag::InitOnly)
    );
    reset_grf_config(true);
    assert!(
        !configs(GRFCONFIG.get())[0]
            .flags
            .test(GRFConfigFlag::InitOnly)
    );

    // GetGRFConfig with a mask matches the first config whose masked ID does.
    assert_eq!(
        get_grf_config(0x0000_0013, 0x0F),
        list_at(GRFCONFIG.get(), 2)
    );
    assert!(get_grf_config(5, u32::MAX).is_null());
    clear_lists();
}

#[test]
#[expect(unsafe_code, reason = "the test's live config")]
fn parameter_values_and_defaults() {
    let c = new_config(config(1, 1, 0));
    let mut full = GRFParameterInfo::new(0);
    full.min_value = 5;
    full.max_value = 100;
    let mut bits = GRFParameterInfo::new(2);
    bits.first_bit = 4;
    bits.num_bit = 3;
    bits.def_value = 6;
    let mut past = GRFParameterInfo::new(6);
    past.def_value = 77;

    // A parameter past the vector's end reads 0, and a write grows the vector to it.
    // Place `full` at row 0 and mapped bitfield `bits` (param_nr = 2 != row 1) at row 1,
    // with an absent descriptor at row 2 (falling back to `GRFParameterInfo::new(2)`).
    let infos = [
        OptionalGRFParameterInfo {
            has_value: true,
            value: full.clone(),
        },
        OptionalGRFParameterInfo {
            has_value: true,
            value: bits.clone(),
        },
        OptionalGRFParameterInfo::none(),
        OptionalGRFParameterInfo {
            has_value: true,
            value: past.clone(),
        },
    ];
    for info in infos {
        // SAFETY: The test owns the config, and no body runs during the push.
        unsafe { (*c).param_info.push(info) };
    }
    // SAFETY: The test owns the config.
    let value = move |info: &GRFParameterInfo| unsafe { (*c).get_value(info) };
    let param = move || {
        // SAFETY: The test owns the config, and the slice is copied before the next write.
        unsafe { (*c).param.to_vec() }
    };
    assert_eq!(value(&full), 0);
    take();
    // SAFETY: The test owns the config.
    unsafe { (*c).set_param_value_at(0, 1) };
    assert_eq!(param(), [5]);
    // SAFETY: The test owns the config.
    unsafe { (*c).set_param_value_at(0, 1000) };
    assert_eq!(value(&full), 100);
    // Row 1 maps to param_nr 2 (not 1); 0xFF clamps to nothing above max_value (u32::MAX) and
    // SB writes it over three bits at bit 4 of param[2], leaving param[1] untouched.
    // SAFETY: The test owns the config.
    unsafe { (*c).set_param_value_at(1, 0xFF) };
    assert_eq!(param(), [100, 0, 0xFF0]);
    assert_eq!(value(&bits), 7);
    // Row 2 has no descriptor and falls back to `GRFParameterInfo::new(2)` (full 32-bit word).
    // SAFETY: The test owns the config.
    unsafe { (*c).set_param_value_at(2, 0x1234_5678) };
    assert_eq!(param(), [100, 0, 0x1234_5678]);
    // Each write dirties the options window's NewGRF state, and nothing else.
    let dirty = Effect::SetWindowDirty(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
    );
    assert_eq!(take(), [dirty; 4]);

    // Defaults clear the parameters first, then apply only with has_param_defaults.
    // Row 0 (`full`, def_value 0) clamps to min_value 5; row 1 (`bits`, def_value 6) writes
    // 0x60 into param[2]; row 3 (`past`, def_value 77) writes 77 into param[6].
    set_parameter_defaults(c);
    assert_eq!(param(), Vec::<u32>::new());
    // SAFETY: As above.
    unsafe { (*c).has_param_defaults = true };
    set_parameter_defaults(c);
    assert_eq!(param(), [5, 0, 0x60, 0, 0, 0, 77]);
    delete_config(c);
}

#[test]
fn clone_shares_texts_and_copies_the_rest() {
    let mut c = config(1, 1, 3);
    c.flags.set(GRFConfigFlag::Copy);
    c.flags.set(GRFConfigFlag::Static);
    c.name = texts(b"name");
    c.errors.push(GRFError::new(
        StringID::from_base(1),
        2,
        StringID::from_base(3),
    ));
    c.param_info.push(OptionalGRFParameterInfo {
        has_value: true,
        value: GRFParameterInfo::new(0),
    });
    c.param.push(9);

    let mut copy = c.clone();
    assert!(!copy.flags.test(GRFConfigFlag::Copy) && copy.flags.test(GRFConfigFlag::Static));
    // The text list is shared: a text added through either holder is seen by both.
    assert_eq!(copy.name.list(), c.name.list());
    crate::newgrf_text::add_default_grf_text_to_wrapper(&mut copy.name, b"renamed");
    assert_eq!(text_of(&c.name), Some(b"renamed".to_vec()));
    // Errors, parameter info and parameters are deep.
    copy.errors[0].nfo_line = 5;
    copy.param_info[0].value.max_value = 1;
    copy.param[0] = 1;
    assert_eq!(
        (
            c.errors[0].nfo_line,
            c.param_info[0].value.max_value,
            c.param[0]
        ),
        (2, u32::MAX, 9)
    );
    // The last holder frees the list.
    drop(c);
    assert_eq!(text_of(&copy.name), Some(b"renamed".to_vec()));
}

/// A wrapper's selected text, copied out of the shared list before anything adds to it.
#[expect(unsafe_code, reason = "the selected text's raw span, read at once")]
fn text_of(text: &GRFTextWrapper) -> Option<Vec<u8>> {
    // SAFETY: The span names the list's live text, and nothing adds to the list before the
    // copy.
    crate::newgrf_text::get_grf_string_from_grf_text_wrapper(text)
        .map(|span| unsafe { span.bytes() }.to_vec())
}

/// The window calls, all of them during the modal progress, join the calls that
/// `gfxinit::testing` records.
fn window(effect: &Effect) {
    let name = match effect {
        Effect::InvalidateWindowClassesData(WindowClass::WC_NETWORK_WINDOW, 0, false) => "network",
        Effect::InvalidateWindowClassesData(WindowClass::WC_SAVELOAD, 0, true) => "saveload",
        Effect::InvalidateWindowData(WindowClass::WC_GAME_OPTIONS, _, 1, true) => "options",
        Effect::CloseWindowByClass(WindowClass::WC_MODAL_PROGRESS, 0) => "close",
        _ => "other",
    };
    assert!(crate::progress::has_modal_progress());
    crate::gfxinit::testing::record(name);
}

/// Scan without a search path, so that no file is found: the result, the calls, and the count
/// of files in the settings, which was 9 before.
#[expect(unsafe_code, reason = "the skip flag of the test's process")]
fn scan(skip: i32, exit_game: bool, scanned: Option<bool>) -> (bool, Vec<String>, u32, i32) {
    let count = &crate::settings_type::settings_client()
        .gui
        .last_newgrf_count;
    count.set(9);
    crate::gfxinit::testing::install(
        &crate::gfxinit::testing::table(),
        &crate::test_tables::SHARED,
        |_| {},
    );
    crate::openttd::set_exit_game(exit_game);
    // SAFETY: One thread of the test's process uses the flag.
    unsafe { *SKIP_ALL_NEWGRF_SCANNING.get() = skip };
    take();
    crate::window_func::testing::observe(Some(window));
    crate::gfxinit::testing::take();
    crate::gfx_func::testing::watch_screen();
    let result = scan_newgrf_files(scanned.map(|result| {
        move || {
            crate::gfxinit::testing::record("scanned");
            result
        }
    }));
    // A callback that raised leaves the game modal.
    assert_eq!(crate::progress::has_modal_progress(), !result);
    crate::progress::set_modal_progress(false);
    crate::window_func::testing::observe(None);
    assert!(crate::gfx_func::testing::take_whole_screen_dirty());
    // SAFETY: As above.
    let skip = unsafe { *SKIP_ALL_NEWGRF_SCANNING.get() };
    (result, crate::gfxinit::testing::take(), count.get(), skip)
}

/// What a scan does up to its callback, and after it.
const BEFORE: [&str; 3] = ["network", "saveload", "options"];
const AFTER: [&str; 1] = ["close"];

/// The calls of a scan with `middle` between them.
fn calls<'a>(middle: &[&'a str]) -> Vec<&'a str> {
    [&BEFORE[..], middle, &AFTER].concat()
}

/// `-Q` skips one scan and `-QQ` every one. The count stays, and all else happens each time.
#[test]
fn a_skipped_scan_still_tells_the_windows() {
    let scanned = calls(&["scanned"]);
    let (result, made, count, skip) = scan(0, false, Some(true));
    assert_eq!((result, count, skip), (true, 0, 0));
    assert_eq!(made, scanned);
    let (result, made, count, skip) = scan(1, false, Some(true));
    assert_eq!((result, count, skip), (true, 9, 0));
    assert_eq!(made, scanned);
    let (result, made, count, skip) = scan(2, false, Some(true));
    assert_eq!((result, count, skip), (true, 9, 2));
    assert_eq!(made, scanned);

    // No callback, and one that a game about to end does not call.
    assert_eq!(scan(0, false, None).1, calls(&[]));
    assert_eq!(scan(0, true, Some(true)).1, calls(&[]));
}

/// The exception leaves the modal progress and its window as they are.
#[test]
fn a_callback_that_raises_skips_the_closing_steps() {
    let (result, made, ..) = scan(0, false, Some(false));
    assert!(!result);
    assert_eq!(made, [&BEFORE[..], &["scanned"]].concat());
}

/// The checksum of a container of version 2 ends with its data section, and that of any other
/// file with the file.
#[test]
fn the_data_section_ends_a_container_of_version_2() {
    let dir = crate::test_kit::TestDir::new();
    let size = |contents: &[u8]| {
        let name = dir.write("file", contents);
        let mut file = FileHandle::open(&name, b"rb").expect("the file");
        grf_get_size_of_data_section(&mut file)
    };
    let container = |offset: u32| {
        [
            &b"\0\0GRF\x82\r\n\x1a\n"[..],
            &offset.to_le_bytes(),
            b"data",
        ]
        .concat()
    };
    assert_eq!(size(&container(0x0102_0304)), 14 + 0x0102_0304);
    assert_eq!(size(&container((1 << 30) - 1)), 14 + (1 << 30) - 1);
    assert_eq!(size(&container(1 << 30)), usize::MAX);
    assert_eq!(size(&container(4)[..13]), usize::MAX);
    assert_eq!(size(b"\x01\0GRF\x82\r\n\x1a\n\x04\0\0\0data"), usize::MAX);
}

#[test]
fn parameters_are_listed_with_spaces() {
    let mut c = config(1, 1, 1);
    assert_eq!(grf_build_param_list(&c), "");
    c.set_params(&[0, 12, u32::MAX]);
    assert_eq!(grf_build_param_list(&c), "0 12 4294967295");
}
