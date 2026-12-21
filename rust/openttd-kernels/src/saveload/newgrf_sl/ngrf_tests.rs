//! Tests of the `NGRF` chunk against expectations written from `newgrf_sl.cpp`, through the
//! production codec over hand-built bytes. Each test holds the process-wide lock for the game
//! mode and `_grfconfig`, then the codec's, and leaves `_grfconfig` empty.

use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_STRING, FILE_U8, FILE_U32, TestCodec, array, field, gamma,
};
use super::super::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
use super::NGRF;
use crate::industrytype::NativeVec;
use crate::newgrf_config::{
    GRFConfig, GRFConfigFlag, GRFConfigList, append_to_grf_config_list, clear_grf_config_list,
    grfconfig, list_at, list_len, new_config,
};
use crate::openttd::GameMode;

/// `SLE_FILE_HAS_LENGTH_FIELD`.
const HAS_LENGTH: u8 = 0x10;

/// A saved string: its gamma length and bytes.
fn string(bytes: &[u8]) -> Vec<u8> {
    [gamma(bytes.len()), bytes.to_vec()].concat()
}

/// The header of every field.
fn full_header() -> Vec<u8> {
    [
        field(FILE_STRING, b"filename"),
        field(FILE_U32, b"ident.grfid"),
        field(FILE_U8 | HAS_LENGTH, b"ident.md5sum"),
        field(FILE_U32, b"version"),
        field(FILE_U32 | HAS_LENGTH, b"param"),
        field(FILE_U8, b"num_params"),
        field(FILE_U8, b"palette"),
        vec![0],
    ]
    .concat()
}

/// A row of every field: `filename`, `grfid`, a zero checksum, version 0, the 128
/// parameters, `num_params` and palette 0.
fn full_row(filename: &[u8], grfid: u32, param: &[u32], num_params: u8) -> Vec<u8> {
    let mut params = [0u32; 128];
    params[..param.len()].copy_from_slice(param);
    [
        string(filename),
        grfid.to_be_bytes().to_vec(),
        gamma(16),
        vec![0; 16],
        vec![0; 4],
        gamma(128),
        params.iter().flat_map(|p| p.to_be_bytes()).collect(),
        vec![num_params, 0],
    ]
    .concat()
}

/// The filename, GRF ID, parameters and palette of each config of `list`.
#[expect(unsafe_code, reason = "reads the live configs of the list")]
fn configs(list: *const GRFConfigList) -> Vec<(Vec<u8>, u32, Vec<u32>, u8)> {
    (0..list_len(list))
        .map(|i| {
            // SAFETY: A live config of the list, under the test's lock.
            let c = unsafe { &*list_at(list, i) };
            (
                c.filename.to_vec(),
                c.ident.grfid,
                c.param.to_vec(),
                c.palette,
            )
        })
        .collect()
}

/// Hold the lock in `mode`, run `test`, then empty `_grfconfig` and restore the mode.
fn in_mode(mode: GameMode, test: impl FnOnce()) {
    let _statics = crate::script_config::tests::statics();
    let saved_mode = crate::session::game_mode();
    crate::session::set_game_mode(mode);
    clear_grf_config_list(grfconfig());
    test();
    clear_grf_config_list(grfconfig());
    crate::session::set_game_mode(saved_mode);
}

/// `num_params` above the array's length takes the whole array; a header without `param`
/// and `num_params` gives each row the values of the row before.
#[test]
fn rows_without_parameters_keep_the_rows_before() {
    in_mode(GameMode::GM_NORMAL, || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let all: Vec<u32> = (1..=128).collect();
        let loaded = codec.load(
            &NGRF,
            &array(
                CH_TABLE,
                Some(&full_header()),
                &[
                    &full_row(b"a.grf", 1, &all, 200),
                    &full_row(b"b.grf", 2, &[9, 8, 7], 2),
                ],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(
            configs(grfconfig()),
            [
                (b"a.grf".to_vec(), 1, all, 0),
                (b"b.grf".to_vec(), 2, vec![9, 8], 0)
            ]
        );

        let header = [
            field(FILE_STRING, b"filename"),
            field(FILE_U32, b"ident.grfid"),
            vec![0],
        ]
        .concat();
        let row = [string(b"c.grf"), 3u32.to_be_bytes().to_vec()].concat();
        let loaded = codec.load(&NGRF, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(
            configs(grfconfig()),
            [(b"c.grf".to_vec(), 3, vec![9, 8], 0)]
        );
    });
}

/// Before `SLV_101` the palette is not saved, and the load sets a suitable one: the default
/// palette setting's.
#[test]
fn a_load_before_101_sets_the_palette() {
    in_mode(GameMode::GM_NORMAL, || {
        extern "C" fn unused_random(_: *mut std::ffi::c_void) -> u32 {
            unreachable!()
        }
        let codec = TestCodec::new(SaveLoadVersion(100));
        let shared = crate::services::Services {
            settings: crate::test_kit::leak(crate::settings_type::SettingAddresses {
                newgrf_default_palette: &1,
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..crate::services::fixture(std::ptr::null_mut(), unused_random)
        };
        let services = OpenTTDSaveLoadServices {
            shared: &raw const shared,
            ..codec.services()
        };
        let row = [
            string(b"old.grf"),
            7u32.to_be_bytes().to_vec(),
            vec![0; 16],
            [5u32, 6].iter().flat_map(|p| p.to_be_bytes()).collect(),
            vec![0; 126 * 4],
            vec![1],
        ]
        .concat();
        let loaded = TestCodec::load_with(&services, &NGRF, &array(CH_ARRAY, None, &[&row]));
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(
            configs(grfconfig()),
            [(b"old.grf".to_vec(), 7, vec![5], 1)],
            "GRFP_USE_WINDOWS"
        );
    });
}

/// The intro game must not use `NewGRF`.
#[test]
fn the_menu_rejects_newgrf() {
    in_mode(GameMode::GM_MENU, || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = codec.load(
            &NGRF,
            &array(
                CH_TABLE,
                Some(&full_header()),
                &[&full_row(b"a.grf", 1, &[], 0)],
            ),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"The intro game must not use NewGRF");
    });
}

/// `LoadCheck` fills the preview's list and leaves `_grfconfig`.
#[test]
fn load_check_fills_the_preview_list() {
    in_mode(GameMode::GM_NORMAL, || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        append_to_grf_config_list(
            grfconfig(),
            new_config(GRFConfig::new(NativeVec::from_vec(b"keep".to_vec()))),
        );
        let mut preview: GRFConfigList = NativeVec::new();
        let services = OpenTTDSaveLoadServices {
            load_check_grfconfig: &raw mut preview,
            ..codec.services()
        };
        let loaded = TestCodec::load_check_with(
            &services,
            &NGRF,
            &array(
                CH_TABLE,
                Some(&full_header()),
                &[&full_row(b"a.grf", 1, &[4], 1)],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(
            configs(&raw const preview),
            [(b"a.grf".to_vec(), 1, vec![4], 0)]
        );
        assert_eq!(configs(grfconfig()), [(b"keep".to_vec(), 0, vec![], 0)]);
        clear_grf_config_list(&raw mut preview);
    });
}

/// A save skips the static and init-only configs and numbers the others from 0.
#[test]
fn save_skips_static_and_init_only_configs() {
    in_mode(GameMode::GM_NORMAL, || {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        for (name, grfid, flag) in [
            (&b"a.grf"[..], 1, None),
            (b"s.grf", 2, Some(GRFConfigFlag::Static)),
            (b"i.grf", 3, Some(GRFConfigFlag::InitOnly)),
            (b"d.grf", 4, None),
        ] {
            let mut c = GRFConfig::new(NativeVec::from_vec(name.to_vec()));
            c.ident.grfid = grfid;
            c.set_params(&[grfid * 10]);
            if let Some(flag) = flag {
                c.flags.set(flag);
            }
            append_to_grf_config_list(grfconfig(), new_config(c));
        }

        let mut expected = b"NGRF".to_vec();
        expected.push(CH_TABLE);
        for element in [
            full_header(),
            full_row(b"a.grf", 1, &[10], 1),
            full_row(b"d.grf", 4, &[40], 1),
        ] {
            expected.extend(gamma(element.len() + 1));
            expected.extend(element);
        }
        expected.push(0);

        let (status, bytes) = codec.save(&NGRF);
        assert_eq!(status, Ok(()));
        assert_eq!(bytes, expected);
    });
}
