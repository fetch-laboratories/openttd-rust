/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no run shows of the lists of base sets: the windows' numbering of them, the choice
//! between sets that never lie side by side, and the content check. Expectations come from the
//! original `base_media_func.h`, `gfxinit.cpp` and `sound.cpp`.

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::gfx_type::PaletteType;
use crate::gfxinit::testing::install_default;
use crate::newgrf_config::GRFParameterInfo;
use crate::settings_type::SettingAddresses;
use crate::tcp_content_type::ContentType;
use crate::test_kit::TestDir;

/// What the choice of the best set reads.
#[derive(Clone, Copy)]
struct Candidate {
    fallback: bool,
    valid: u32,
    shortname: u32,
    version: &'static [u32],
    palette: PaletteType,
    /// Whether a file is missing.
    missing: bool,
}

/// A complete set.
const PLAIN: Candidate = Candidate {
    fallback: false,
    valid: 1,
    shortname: 1,
    version: &[1],
    palette: PaletteType::PAL_WINDOWS,
    missing: false,
};

fn fill(set: &mut BaseSet, from: Candidate) {
    set.fallback = from.fallback;
    set.valid_files = from.valid;
    set.shortname = from.shortname;
    set.version = NativeVec::from_vec(from.version.to_vec());
    set.found_files = u32::try_from(set.files.len()).unwrap() - u32::from(from.missing);
}

/// The position of the set that `DetermineBestSet` uses.
fn best<T: Set>(make: impl Fn(Candidate) -> T, candidates: &[Candidate]) -> Option<usize> {
    let media = T::media();
    media.clear();
    let sets: Vec<_> = candidates
        .iter()
        .map(|&candidate| media.add_new_set(make(candidate)).cast_const())
        .collect();
    let used = media.determine_best_set();
    let position = sets.iter().position(|&set| set == media.get_used_set());
    assert_eq!(used, position.is_some());
    position
}

fn sounds(from: Candidate) -> SoundsSet {
    let mut set = SoundsSet::new();
    fill(&mut set.base, from);
    set
}

fn graphics(from: Candidate) -> GraphicsSet {
    let mut set = GraphicsSet::new();
    fill(&mut set.base, from);
    set.palette = from.palette;
    set
}

#[test]
fn the_best_set_follows_the_rule_of_its_kind() {
    let fallback = Candidate {
        fallback: true,
        ..PLAIN
    };
    let other = Candidate {
        shortname: 2,
        ..PLAIN
    };
    let fewer = Candidate { valid: 0, ..PLAIN };
    let newer = Candidate {
        version: &[1, 1],
        ..PLAIN
    };
    let missing = Candidate {
        missing: true,
        ..PLAIN
    };
    let dos = Candidate {
        palette: PaletteType::PAL_DOS,
        shortname: 2,
        ..PLAIN
    };
    // The candidates, the best of the sounds or music, and the best graphics.
    let cases: [(&[Candidate], Option<usize>, Option<usize>); 13] = [
        (&[], None, None),
        (&[missing], None, None),
        (&[missing, PLAIN], Some(1), Some(1)),
        (&[PLAIN, other], Some(0), Some(0)),
        (&[fallback, PLAIN], Some(1), Some(1)),
        (
            &[fallback, Candidate { valid: 0, ..PLAIN }],
            Some(1),
            Some(1),
        ),
        // A fallback with more valid files wins over an earlier set.
        (&[fewer, fallback], Some(1), Some(1)),
        (&[fewer, PLAIN], Some(1), Some(1)),
        (&[PLAIN, fewer], Some(0), Some(0)),
        (&[PLAIN, newer], Some(1), Some(1)),
        (&[newer, PLAIN], Some(0), Some(0)),
        // The palette breaks a tie of the graphics alone, and only a tie.
        (&[PLAIN, dos], Some(0), Some(1)),
        (&[PLAIN, Candidate { valid: 0, ..dos }], Some(0), Some(0)),
    ];
    for (index, (candidates, sound, graphic)) in cases.into_iter().enumerate() {
        assert_eq!(best(sounds, candidates), sound, "sounds {index}");
        assert_eq!(best(graphics, candidates), graphic, "graphics {index}");
    }
    // A set in use stays.
    let media = SoundsSet::media();
    media.clear();
    let used = media.use_new_set(sounds(fewer));
    media.add_new_set(sounds(PLAIN));
    assert!(media.determine_best_set());
    assert_eq!(media.get_used_set(), used.cast_const());
}

#[test]
fn the_windows_number_the_usable_sets_and_the_used_one() {
    let media = SoundsSet::media();
    let missing = Candidate {
        missing: true,
        ..PLAIN
    };
    let first = media.add_new_set(sounds(PLAIN)).cast_const();
    let unusable = media.add_new_set(sounds(missing)).cast_const();
    let last = media.add_new_set(sounds(PLAIN)).cast_const();

    assert_eq!(
        (media.get_num_sets(), media.get_index_of_used_set()),
        (2, -1)
    );
    assert_eq!([0, 1].map(|index| media.get_set(index)), [first, last]);

    media.set_used_set(last);
    assert_eq!(
        (media.get_num_sets(), media.get_index_of_used_set()),
        (2, 1)
    );

    media.set_used_set(unusable);
    assert_eq!(
        (media.get_num_sets(), media.get_index_of_used_set()),
        (3, 1)
    );
    let sets = [0, 1, 2].map(|index| media.get_set(index));
    assert_eq!(sets, [first, unusable, last]);
}

/// The message names what is left of the index after the sets before the end.
#[test]
fn an_index_past_the_sets_is_fatal() {
    #[expect(unsafe_code, reason = "the message's live bytes")]
    extern "C" fn fatal_error(message: *const u8, size: usize) {
        let span = ByteSpan {
            data: message,
            size,
        };
        // SAFETY: `fatal_error` passes a live message.
        eprintln!("{}", String::from_utf8_lossy(unsafe { span.bytes() }));
        std::process::exit(4);
    }
    crate::services_assert::isolate_test!(
        isolate_test_ends,
        4,
        "Basesounds::GetSet(): index 2 out of range",
    );
    crate::gfxinit::testing::install(
        crate::gfxinit::testing::table(),
        crate::services::Services {
            fatal_error,
            ..crate::test_tables::SHARED
        },
        SettingAddresses::NULL,
        |_| {},
    );
    let media = SoundsSet::media();
    media.add_new_set(sounds(PLAIN));
    media.get_set(3);
    unreachable!("the error ends the process");
}

#[test]
fn a_description_falls_back_to_the_language_and_the_default() {
    let mut set = BaseSet::new(1);
    set.set_description(b"", b"default");
    set.set_description(b"de", b"old");
    set.set_description(b"pt_BR", b"brazilian");
    set.set_description(b"de", b"german");
    let cases: [(&[u8], &[u8]); 6] = [
        (b"", b"default"),
        (b"de_DE", b"german"),
        (b"de", b"german"),
        (b"pt_BR", b"brazilian"),
        (b"pt_PT", b"default"),
        (b"p", b"default"),
    ];
    for (isocode, description) in cases {
        assert_eq!(set.get_description(isocode), description);
    }
}

/// The text of a set with one entry in `[metadata]` for each kind's need, every file of which is
/// `file` with the checksum `md5`.
pub(crate) fn set_text(kind: &[&str], version: &str, file: &str, md5: &str) -> Vec<u8> {
    let files: String = kind
        .iter()
        .map(|name| format!("{name} = {file}\n"))
        .collect();
    format!(
        "[metadata]\nname = Set\nshortname = SETS\nversion = {version}\ndescription = A set\npalette = DOS\n\
         [files]\n{files}[md5s]\n{file} = {md5}\n[origin]\ndefault = Look elsewhere\n"
    )
    .into_bytes()
}

/// The checksum of the file `abc`, and one of no file here.
const GOOD: &str = "900150983cd24fb0d6963f7d28e17f72";
const BAD: &str = "00000000000000000000000000000000";

fn info(md5sum: MD5Hash) -> ContentInfo {
    ContentInfo {
        r#type: ContentType::CONTENT_TYPE_BASE_SOUNDS.to_underlying(),
        id: 0,
        filesize: 0,
        unique_id: u32::from_le_bytes(*b"SETS"),
        md5sum,
        state: 0,
        upgrade: false,
    }
}

/// Both versions of a set are known to the content list, the older one from the duplicates; one
/// whose file is missing is not.
#[test]
fn the_content_check_finds_duplicates_and_skips_missing_files() {
    install_default();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("baseset/file", b"abc");
    let media = SoundsSet::media();
    let has = |md5sum: bool, md5: &str| {
        let mut hash = [0; MD5_HASH_BYTES];
        assert!(hex_as_array(md5.as_bytes(), &mut hash));
        has_set(BaseSetKind::SOUNDS, &info(hash), md5sum)
    };

    dir.write(
        "baseset/a.obs",
        &set_text(SoundsSet::FILENAMES, "1", "none", GOOD),
    );
    assert_eq!(media.find_sets(), 1);
    assert!(!has(false, GOOD));

    media.clear();
    dir.write(
        "baseset/a.obs",
        &set_text(SoundsSet::FILENAMES, "1", "file", BAD),
    );
    assert_eq!(media.find_sets(), 1);
    dir.write(
        "baseset/a.obs",
        &set_text(SoundsSet::FILENAMES, "1", "file", GOOD),
    );
    assert_eq!(media.find_sets(), 1);
    assert_eq!(media.get_available_sets().len(), 1);
    assert_eq!(media.get_duplicate_sets().len(), 1);
    assert!(has(false, GOOD) && has(true, GOOD) && has(true, BAD));
    assert!(!has(true, "11111111111111111111111111111111"));

    let file = openttd_rust_base_media_try_get_file(BaseSetKind::SOUNDS, &info([0; 16]));
    assert!(file.data.is_null());
}

/// Replace a graphics set by its next version, the old one's extra config having `version` and
/// one parameter: the parameters of the new set, which is used if the old one was.
#[expect(
    unsafe_code,
    reason = "reads and changes the sets of the test's process"
)]
fn replaced(version: u32, use_old: bool) -> Vec<u32> {
    let media = GraphicsSet::media();
    media.clear();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let write = |version: &str| {
        let text = set_text(GraphicsSet::FILENAMES, version, "none", GOOD);
        dir.write("baseset/a.obg", &text);
        assert_eq!(media.find_sets(), 1);
        media.get_available_sets()[0].as_ptr()
    };
    let old = write("1");
    // SAFETY: The sets and their configs live until `clear`, and nothing else reaches them.
    unsafe {
        let config = crate::base_media_graphics::get_or_create_extra_config(old);
        assert_eq!(
            crate::base_media_graphics::get_or_create_extra_config(old),
            config
        );
        (*config).version = version;
        (*config).set_params(&[7]);
    }
    if use_old {
        media.set_used_set(old);
    }

    let new = write("2");
    assert_ne!(new, old);
    let used = if use_old {
        new.cast_const()
    } else {
        std::ptr::null()
    };
    assert_eq!(media.get_used_set(), used);
    // SAFETY: As above.
    unsafe {
        assert_eq!((*(*new).extra_cfg).filename.as_slice(), b"none");
        (*(*new).extra_cfg).param.to_vec()
    }
}

/// `CopyCompatibleConfig` returns where the new config is compatible with the old version, so the
/// parameters reach only a set that is not.
#[test]
fn a_replaced_graphics_set_hands_on_its_use_and_an_incompatible_config() {
    install_default();
    assert_eq!(replaced(0, true), [0; 0]);
    assert_eq!(replaced(5, false), [7]);
    assert_eq!(replaced(5, true), [7]);
}

/// Only a config with parameter information makes the set configurable.
#[test]
#[expect(
    unsafe_code,
    reason = "reads and changes the set of the test's process"
)]
fn a_set_is_configurable_by_its_extra_grf() {
    use crate::base_media_graphics::openttd_rust_graphics_set_is_configurable as configurable;
    install_default();
    let mut set = graphics(PLAIN);
    set.base.files[crate::base_media_graphics::GraphicsFileType::GFT_EXTRA.index()].filename =
        NativeVec::from_vec(b"none".to_vec());
    let set = GraphicsSet::media().add_new_set(set);
    // SAFETY: The set lives for the process, and nothing else reaches it.
    unsafe {
        assert_eq!(configurable(set), 0);
        let mut info = crate::newgrf_config::OptionalGRFParameterInfo::none();
        info.value = GRFParameterInfo::new(0);
        (*(*set).extra_cfg).param_info.push(info);
        assert_eq!(configurable(set), 1);
    }
}
