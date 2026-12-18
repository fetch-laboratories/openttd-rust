//! `ScriptLog::Log` against `script_log.cpp`: the 400-line limit, the cut at the first
//! newline and the debug line's letter.

use super::*;
use crate::company_type::CompanyID;

/// The active instance's lines as text.
fn lines() -> Vec<Vec<u8>> {
    crate::script_host::log_data_snapshot()
        .into_iter()
        .map(|(text, _, _)| text)
        .collect()
}

/// Test 2: line 401 removes line 1; a text is cut at its first `\n` and kept whole without
/// one; the debug line carries the level's letter (the recording table passes `script`
/// levels up to 1).
#[test]
fn log_keeps_400_lines_cuts_at_newline_and_prints_the_letter() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::window_func::testing::take();
    crate::debug::tests::take();
    crate::script_host::test_support::with_active_host(CompanyID::from_base(3), || {
        for n in 0..400 {
            log(ScriptLogType::LOG_INFO, format!("line {n}").as_bytes());
        }
        log(ScriptLogType::LOG_ERROR, b"kept\ncut");
        let text = lines();
        assert_eq!(text.len(), 400);
        assert_eq!(text[0], b"line 1");
        assert_eq!(text[399], b"kept");
        log(ScriptLogType::LOG_SQ_ERROR, b"whole");
        assert_eq!(lines()[399], b"whole");
        let last = crate::script_host::log_data_snapshot().pop();
        assert_eq!(
            last,
            Some((b"whole".to_vec(), ScriptLogType::LOG_SQ_ERROR, 0))
        );
    });
    let printed: Vec<_> = crate::debug::tests::take()
        .into_iter()
        .filter(|(category, _, _)| category == "script")
        .map(|(_, level, text)| (level, String::from_utf8(text).unwrap()))
        .collect();
    let root = CompanyID::from_base(0xFF).base();
    assert_eq!(
        printed,
        [
            (1, format!("[{root}] [E] kept")),
            (0, format!("[{root}] [S] whole")),
        ]
    );
}

/// The debug line's letter of each of the five levels, and of an unknown one; the recording
/// debug table prints only levels 0 and 1, so the letters of the others are read here.
#[test]
fn each_level_has_the_original_letter() {
    let letters: Vec<u8> = (0..6).map(|l| letter(ScriptLogType(l))).collect();
    assert_eq!(letters, b"SEPWI?");
}
