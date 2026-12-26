/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the order of a change and of the error of a list.

use super::*;
use crate::driver::{CUR_RESOLUTION, Dimension};
use crate::saveload::descriptor::sleg_var;
use crate::settings_internal::{IntSettingDesc, Limits, SettingCategory, SettingFlags};
use crate::table::strings::STR_NULL;
use std::sync::Mutex;

/// The changed variable.
static VALUE: GameState<i32> = GameState::new(0);
/// What the callbacks saw: the checked value, or the new value and the variable's.
static CALLS: Mutex<Vec<(i32, Option<i32>)>> = Mutex::new(Vec::new());

/// The variable.
#[expect(unsafe_code, reason = "loads the test's static")]
fn value() -> i32 {
    // SAFETY: The test's one thread.
    unsafe { VALUE.get().read() }
}

/// Refuse 13, and make 21 of 20.
fn pre_check(new_value: &mut i32) -> bool {
    CALLS.lock().unwrap().push((*new_value, None));
    if *new_value == 20 {
        *new_value = 21;
    }
    *new_value != 13
}

fn post_callback(new_value: i32) {
    CALLS.lock().unwrap().push((new_value, Some(value())));
}

/// `ChangeValue` stops after a check that refuses, or that leaves the old value, without a
/// callback or a window; else it stores the value of the check, then calls the callback, then
/// marks the options window.
#[test]
fn a_change_runs_its_callback_after_the_write_and_none_once_refused() {
    let sd = SettingDesc::new(
        SettingFlags::EMPTY,
        false,
        sleg_var(b"value", VALUE.get().cast(), VarTypes::SLE_INT32),
        Limits {
            cat: SettingCategory::SC_NONE,
            min: 1,
            max: 30,
            interval: 0,
        },
        Body::Int(IntSettingDesc {
            def: 5,
            str: STR_NULL,
            str_help: STR_NULL,
            str_val: STR_NULL,
            pre_check: Some(pre_check),
            post_callback: Some(post_callback),
            get_title_cb: None,
            get_help_cb: None,
            get_value_params_cb: None,
            get_def_cb: None,
            get_range_cb: None,
        }),
    );
    let dirty = [crate::window_func::testing::Effect::SetWindowClassesDirty(
        WindowClass::WC_GAME_OPTIONS,
    )];
    sd.write_int(std::ptr::null_mut(), 7);
    for (new_value, calls, stored) in [
        (13, vec![(13, None)], 7),
        (7, vec![(7, None)], 7),
        (20, vec![(20, None), (21, Some(21))], 21),
        // The value is made valid before the check.
        (99, vec![(30, None), (30, Some(30))], 30),
    ] {
        let changes = stored != value();
        crate::window_func::testing::take();
        sd.change_int_value(std::ptr::null_mut(), new_value);
        assert_eq!(std::mem::take(&mut *CALLS.lock().unwrap()), calls);
        assert_eq!(value(), stored, "{new_value}");
        let effects = crate::window_func::testing::take();
        assert_eq!(effects, dirty[..usize::from(changes)], "{new_value}");
    }
}

/// A list whose text has too many or too few numbers, or none, reports one error with its name
/// and takes its default.
#[test]
#[expect(unsafe_code, reason = "loads and stores the setting's static")]
fn a_bad_list_reports_one_error_and_takes_its_default() {
    let mut rows = MISC_SETTINGS.iter();
    let sd = rows.find(|sd| sd.name() == b"resolution").expect("a row");
    let resolution = |width, height| Dimension { width, height };
    for (text, expected) in [
        ("640,480", Some(resolution(640, 480))),
        ("640 480", Some(resolution(640, 480))),
        ("640,480,1", None),
        ("640", None),
        ("640,", None),
        ("wide", None),
    ] {
        // SAFETY: The test's one thread.
        unsafe { CUR_RESOLUTION.get().write(resolution(1, 2)) };
        let mut item = IniItem::new(b"resolution");
        item.set_value(text.as_bytes());
        sd.parse_item(Some(&item), std::ptr::null_mut());
        let errors: Vec<EncodedString> = (expected.is_none())
            .then(|| {
                let name = StringParameterData::String(b"resolution");
                get_encoded_string(STR_CONFIG_ERROR_ARRAY, &[name])
            })
            .into_iter()
            .collect();
        assert_eq!(take_errors(), errors, "{text}");
        // SAFETY: As above.
        let stored = unsafe { CUR_RESOLUTION.get().read() };
        let expected = expected.unwrap_or(resolution(0, 0));
        let sizes = [stored, expected].map(|size| (size.width, size.height));
        assert_eq!(sizes[0], sizes[1], "{text}");
    }
}
