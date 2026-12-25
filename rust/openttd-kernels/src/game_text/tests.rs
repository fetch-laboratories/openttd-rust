//! The choice of the current language and what a failed compile leaves, against `game_text.cpp`.

use super::*;

/// A language file.
fn language(language: &[u8], lines: &[&[u8]]) -> LanguageStrings {
    LanguageStrings {
        language: language.to_vec(),
        lines: lines.iter().map(|line| line.to_vec()).collect(),
    }
}

/// The game changes its language to `name`: the string 0 then, `None` for `STR_UNDEFINED`.
#[expect(unsafe_code, reason = "calls the export as `ReadLanguagePack` does")]
fn string_in(name: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: `name` outlives the call.
    unsafe { openttd_rust_game_text_set_language(ByteSpan::of(name)) };
    with_current(|gs| {
        gs.string(StringIndexInTab::from_base(0))
            .map(<[u8]>::to_vec)
    })
}

/// The strings are those of the current language, or of the first without a match; a compile that
/// fails in the master file leaves no language to choose, and one that fails in a translation
/// leaves those before it, chosen only when the game next changes its language.
#[test]
fn the_current_language_is_the_match_or_the_first_or_none() {
    crate::debug::tests::take();
    assert_eq!(string_in(b"german"), None);

    let english: &[&[u8]] = &[b"GS_A :Plain"];
    start_load();
    add_loaded(language(b"english", english));
    add_loaded(language(b"german", &[b"GS_A :Einfach"]));
    assert_eq!(finish_load(), Ok(()));
    let current = || {
        with_current(|gs| {
            gs.string(StringIndexInTab::from_base(0))
                .map(<[u8]>::to_vec)
        })
    };
    assert_eq!(current().as_deref(), Some(&b"Einfach"[..]));
    assert_eq!(string_in(b"french").as_deref(), Some(&b"Plain"[..]));
    assert_eq!(string_in(b"german").as_deref(), Some(&b"Einfach"[..]));

    start_load();
    add_loaded(language(b"english", &[b"GS_A :{9NUM}"]));
    assert_eq!(finish_load(), Err(Fatal));
    assert_eq!(string_in(b"english"), None);

    start_load();
    add_loaded(language(b"english", english));
    add_loaded(language(b"german", &[b"no delimiter"]));
    assert_eq!(finish_load(), Err(Fatal));
    assert_eq!(current(), None);
    assert_eq!(string_in(b"german").as_deref(), Some(&b"Plain"[..]));

    let messages: Vec<_> = crate::debug::tests::take()
        .into_iter()
        .map(|(category, _, line)| (category, String::from_utf8(line).unwrap()))
        .collect();
    let line = |text: &str| ("script".to_owned(), text.to_owned());
    assert_eq!(
        messages,
        [
            // The version's pass finds it, after the file's last line.
            line("english:2: FATAL: missing arg #"),
            line("german:1: error: Line has no ':' delimiter"),
        ]
    );
}
