//! List every module that invokes `layouts!`, `shared_records!` or `service_table!`, so `abi::layout` needs no registry file,
//! generate `table::strings` from the master language file as strgen assigns its IDs, and
//! generate the tables of `table::settings` from `src/table/settings/*.ini`, and the widget IDs of
//! `widgets` from `src/widgets/*.h`.

#[path = "build/settingsgen.rs"]
mod settingsgen;
#[path = "build/widgetsgen.rs"]
mod widgetsgen;

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::{env, fs, io};

fn write_if_changed(path: &Path, contents: &str) -> io::Result<()> {
    if fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(());
    }
    fs::write(path, contents)
}

fn collect(dir: &Path, module: &str, found: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        let name = if module.is_empty() {
            stem.to_owned()
        } else {
            format!("{module}::{stem}")
        };
        if path.is_dir() {
            collect(&path, &name, found)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") && !["lib", "abi"].contains(&stem)
        {
            if name == "native_test_support"
                && env::var_os("CARGO_FEATURE_NATIVE_TEST_SUPPORT").is_none()
            {
                continue;
            }
            let source = fs::read_to_string(&path)?.replace("\r\n", "\n");
            for (marker, function) in [
                ("layouts! {\n    fn abi_layout;", "abi_layout"),
                ("shared_records! {\n    fn abi_record;", "abi_record"),
                (
                    "service_table! {\n    fn abi_service_table;",
                    "abi_service_table",
                ),
            ] {
                if source.contains(marker) {
                    found.push(format!("crate::{name}::{function}"));
                }
            }
        }
    }
    Ok(())
}

/// The constants of `table/strings.h`, in `openttd-strgen`'s text.
fn write_strings(out_dir: &Path) -> io::Result<()> {
    const MASTER_LANG_FILE: &str = "../../src/lang/english.txt";
    println!("cargo:rerun-if-changed={MASTER_LANG_FILE}");
    println!("cargo:rerun-if-changed=../openttd-core/src");
    println!("cargo:rerun-if-changed=../openttd-strgen/src");
    let strings = openttd_strgen::strgen::master_strings(&fs::read(MASTER_LANG_FILE)?)
        .map_err(|error| io::Error::other(format!("{MASTER_LANG_FILE}: {error}")))?;
    write_if_changed(
        &out_dir.join("strings.rs"),
        &openttd_strgen::table_strings::write(&strings),
    )
}

/// The setting tables. `CMake` passes whether the C++ build is a dedicated server's alone; without
/// it, as in a check that links nothing, it is not.
fn write_settings(out_dir: &Path) -> io::Result<()> {
    const SETTINGS: &str = "../../src/table/settings";
    const DEDICATED: &str = "OPENTTD_DEDICATED";
    const SSE: &str = "OPENTTD_SSE";
    println!("cargo:rerun-if-changed={SETTINGS}");
    println!("cargo:rerun-if-changed=build");
    println!("cargo:rerun-if-env-changed={DEDICATED}");
    println!("cargo:rerun-if-env-changed={SSE}");
    println!("cargo:rustc-check-cfg=cfg(openttd_dedicated)");
    println!("cargo:rustc-check-cfg=cfg(openttd_sse)");
    let dedicated = env::var_os(DEDICATED).is_some();
    if dedicated {
        println!("cargo:rustc-cfg=openttd_dedicated");
    }
    let sse = match env::var_os(SSE) {
        Some(value) => value == "1",
        None => matches!(
            env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
            Ok("x86" | "x86_64")
        ),
    };
    if sse {
        println!("cargo:rustc-cfg=openttd_sse");
    }
    let tables = settingsgen::tables(Path::new(SETTINGS), dedicated).map_err(io::Error::other)?;
    write_if_changed(&out_dir.join("settings.rs"), &tables)
}

/// The widget IDs.
fn write_widgets(out_dir: &Path) -> io::Result<()> {
    const WIDGETS: &str = "../../src/widgets";
    println!("cargo:rerun-if-changed={WIDGETS}");
    let constants = widgetsgen::constants(Path::new(WIDGETS)).map_err(io::Error::other)?;
    write_if_changed(&out_dir.join("widgets.rs"), &constants)
}

/// `icu.rs` binds the installed ICU library, which ends each symbol with the suffix `CMake`
/// passes. Without one, as in a check that links nothing, the names have none.
fn link_icu() {
    const SUFFIX: &str = "OPENTTD_ICU_SUFFIX";
    println!("cargo:rerun-if-env-changed={SUFFIX}");
    println!(
        "cargo:rustc-env={SUFFIX}={}",
        env::var(SUFFIX).unwrap_or_default()
    );
    println!("cargo:rustc-link-lib=icui18n");
    println!("cargo:rustc-link-lib=icuuc");
}

/// What `CMake` reads from the headers of installed libraries: the version of Allegro's and
/// SDL2's headers, and the name of the library that the Windows SDK's `XAudio2` wants. Without
/// them, as in a check that links nothing, they are 0 and empty.
fn pass_sound_libraries() {
    for (name, default) in [
        ("OPENTTD_ALLEGRO_VERSION", "0"),
        ("OPENTTD_SDL2_VERSION", "0"),
        ("OPENTTD_SDL2_HAS_HINT_APP_NAME", "0"),
        ("OPENTTD_SDL2_HAS_HINT_MOUSE_AUTO_CAPTURE", "0"),
        ("OPENTTD_XAUDIO2_DLL", ""),
    ] {
        println!("cargo:rerun-if-env-changed={name}");
        let value = env::var(name).unwrap_or_else(|_| default.to_owned());
        println!("cargo:rustc-env={name}={value}");
    }
}

/// The compile-time survey key (`OPTION_SURVEY_KEY`), or empty when unset.
fn pass_survey_key() {
    const KEY: &str = "OPENTTD_SURVEY_KEY";
    println!("cargo:rerun-if-env-changed={KEY}");
    let value = env::var(KEY).unwrap_or_default();
    println!("cargo:rustc-env={KEY}={value}");
}

/// What `rustc -V` prints, which the survey names.
fn pass_compiler() -> io::Result<()> {
    let rustc = env::var_os("RUSTC").expect("Cargo names the compiler to build scripts");
    let output = Command::new(rustc).arg("-V").output()?;
    let version = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    println!("cargo:rustc-env=OPENTTD_RUSTC_VERSION={}", version.trim());
    Ok(())
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=src");
    // Set by tools/migration.py (RUST_SANITIZER_FLAGS) for the AddressSanitizer builds.
    println!("cargo:rustc-check-cfg=cfg(openttd_sanitized)");
    // Set by cmake/Rust.cmake when C++ compiles with ThreadSanitizer.
    println!("cargo:rerun-if-env-changed=OPENTTD_TSAN");
    println!("cargo:rustc-check-cfg=cfg(openttd_tsan)");
    if env::var_os("OPENTTD_TSAN").is_some() {
        println!("cargo:rustc-cfg=openttd_tsan");
    }
    let out_dir = env::var("OUT_DIR").expect("Cargo sets OUT_DIR for build scripts");
    write_strings(Path::new(&out_dir))?;
    write_settings(Path::new(&out_dir))?;
    write_widgets(Path::new(&out_dir))?;
    pass_sound_libraries();
    pass_survey_key();
    pass_compiler()?;
    if env::var_os("CARGO_FEATURE_ICU_I18N").is_some() {
        link_icu();
    }
    // The functions that `allegro.rs`, `fluidsynth.rs`, `freetype.rs`, `fontconfig.rs`,
    // `harfbuzz.rs`, `survey.rs` and `sdl2_s.rs` bind.
    for (feature, library) in [
        ("CARGO_FEATURE_ALLEGRO", "alleg"),
        ("CARGO_FEATURE_FLUIDSYNTH", "fluidsynth"),
        ("CARGO_FEATURE_FREETYPE", "freetype"),
        ("CARGO_FEATURE_FONTCONFIG", "fontconfig"),
        ("CARGO_FEATURE_HARFBUZZ_LIBRARY", "harfbuzz"),
        ("CARGO_FEATURE_SDL2", "SDL2"),
    ] {
        if env::var_os(feature).is_some() {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    if env::var_os("CARGO_FEATURE_OPUSFILE").is_some() {
        // soundloader/opus.rs binds the installed library. On Windows Rust.cmake links it, because
        // vcpkg's library is on no search path.
        if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            println!("cargo:rustc-link-lib=opusfile");
        }
    }
    // zlib.rs binds the installed library, which Rust.cmake links on Windows likewise.
    if env::var_os("CARGO_FEATURE_ZLIB").is_some() && env::var_os("CARGO_CFG_WINDOWS").is_none() {
        println!("cargo:rustc-link-lib=z");
    }
    // Windows has a client of its own, whatever features its checks set.
    if env::var_os("CARGO_FEATURE_CURL").is_some() && env::var_os("CARGO_CFG_WINDOWS").is_none() {
        println!("cargo:rustc-link-lib=curl");
    }
    // lzma.rs and lzo.rs bind the installed libraries, which Rust.cmake links on Windows likewise.
    for (feature, library) in [
        ("CARGO_FEATURE_LIBLZMA", "lzma"),
        ("CARGO_FEATURE_LZO", "lzo2"),
    ] {
        if env::var_os(feature).is_some() && env::var_os("CARGO_CFG_WINDOWS").is_none() {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    let mut found = Vec::new();
    collect(Path::new("src"), "", &mut found)?;
    found.sort();
    let mut list = String::from("[\n");
    for name in &found {
        writeln!(list, "    {name} as fn(&str, usize) -> usize,")
            .expect("writing to a String is infallible");
    }
    list.push(']');
    write_if_changed(&Path::new(&out_dir).join("abi_layouts.rs"), &list)
}
