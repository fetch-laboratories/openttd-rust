/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The face variables' bit arithmetic, and the face table, the conversion of the oldest faces
//! and the face codes against the original's (`oracle.txt`, from `tools/oracle-capture.py
//! manager_faces`).
#![deny(unsafe_code)]

use super::*;
use crate::saveload::company_sl::convert_from_old_company_manager_face;
use std::sync::atomic::{AtomicU32, Ordering};

/// The native assertions that failed.
static FAILED: AtomicU32 = AtomicU32::new(0);
/// The bound native check, which `assert_with` calls only on a failure.
extern "C" fn record_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED.fetch_add(1, Ordering::Relaxed);
}

/// A sprite variable at bits 3 to 7 with six valid values.
const VAR: FaceVar = FaceVar {
    r#type: FaceVarType::Sprite,
    position: 0,
    offset: 3,
    length: 5,
    valid_values: 6,
    data: FaceVarData {
        first_sprite: 0,
        affected_vars: 0,
        toggle: FaceVarToggle { off: 0, on: 0 },
    },
    name: StringID::INVALID_STRING_ID,
};

/// `FaceVar::ScaleBits` asserts `val < (1U << length)` and scales any value.
#[test]
fn scale_bits_asserts_the_value_fits_its_length() {
    if crate::services_assert::isolate_test_check(
        "company_manager_face::tests::scale_bits_asserts_the_value_fits_its_length",
        record_failed_check,
    ) {
        return;
    }
    for (value, scaled, failed) in [(31, 5, 0), (0, 0, 0), (32, 6, 1)] {
        assert_eq!(VAR.scale_bits(value), scaled);
        assert_eq!(FAILED.swap(0, Ordering::Relaxed), failed, "value {value}");
    }
}

/// `FaceVar::ChangeBits` holds the value in an `int8_t`: 31 + 127 wraps to -98, which six steps
/// of the valid values bring to 4.
#[test]
fn change_bits_truncates_to_int8() {
    let mut face = CompanyManagerFace {
        bits: u32::MAX,
        ..Default::default()
    };
    assert_eq!(VAR.get_bits(&face), 31);
    assert_eq!(VAR.scale_bits(31), 5);
    VAR.change_bits(&mut face, 0);
    assert_eq!(VAR.get_bits(&face), 1);
    face.bits = u32::MAX;
    VAR.change_bits(&mut face, 127);
    assert_eq!(VAR.get_bits(&face), 4);
    VAR.set_bits(&mut face, 2);
    assert_eq!(VAR.get_bits(&face), 2);
}

/// `SetCompanyManagerFaceStyle` asserts that the style exists.
#[test]
fn set_company_manager_face_style_asserts_its_spec() {
    if crate::services_assert::isolate_test_exit(
        "company_manager_face::tests::set_company_manager_face_style_asserts_its_spec",
    ) {
        return;
    }
    set_company_manager_face_style(&mut CompanyManagerFace::default(), 4);
}

/// A face as the capture prints it: its style, its bits and its label.
fn printed(face: &CompanyManagerFace) -> String {
    let label = String::from_utf8_lossy(face.label());
    format!("{} {} {label}", face.style, face.bits)
}

/// The variables of each style, the old faces and the face codes of the capture.
#[test]
fn faces_match_the_original() {
    let oracle = include_str!("oracle.txt");
    let mut kinds = [0; 3];
    let mut vars = Vec::new();
    for line in oracle.lines().filter(|line| !line.starts_with('#')) {
        let (kind, row) = line.split_once(' ').unwrap();
        match kind {
            "var" => {
                kinds[0] += 1;
                vars.push(row.to_owned());
            }
            "old" => {
                kinds[1] += 1;
                let (old, face) = row.split_once(' ').unwrap();
                let converted = convert_from_old_company_manager_face(old.parse().unwrap());
                assert_eq!(printed(&converted), face, "old face {old}");
            }
            "code" => {
                kinds[2] += 1;
                let (code, face) = row.split_once('|').unwrap();
                let parsed = parse_company_manager_face_code(code.as_bytes());
                let parsed = parsed.map_or_else(|| "none".to_owned(), |face| printed(&face));
                assert_eq!(parsed, face, "face code {code:?}");
            }
            _ => unreachable!("an unknown row: {line}"),
        }
    }
    assert!(kinds.iter().all(|&rows| rows > 0));

    let table = (0..get_num_company_manager_face_styles()).flat_map(|style| {
        let spec = get_company_manager_face_spec(style).unwrap();
        spec.face_vars.iter().map(move |v| {
            let data = match v.r#type {
                FaceVarType::Sprite => format!("{}", v.data.first_sprite),
                FaceVarType::Palette => format!("{}", v.data.affected_vars),
                _ => format!("{},{}", v.data.toggle.off, v.data.toggle.on),
            };
            format!(
                "{style} {} {} {} {} {} {} {data} {}",
                String::from_utf8_lossy(spec.label),
                v.r#type.0,
                v.position,
                v.offset,
                v.length,
                v.valid_values,
                v.name.base()
            )
        })
    });
    assert_eq!(table.collect::<Vec<_>>(), vars);
}
