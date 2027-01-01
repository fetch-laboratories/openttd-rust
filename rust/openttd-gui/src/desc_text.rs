/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The windows' descriptions that are Rust, compared with those of the original, which
//! `desc-oracle.txt` holds in the text that this makes. Those that are still C++ are counted by
//! `src/tests/test_window_desc.cpp`.

use crate::RUST_WINDOW_DESCS;
use openttd_kernels::gui_api::{HotkeyListRecord, NWidgetPart, WidgetType, WindowDescRef};
use openttd_kernels::widget::is_container_widget_type;
use std::collections::HashMap;
use std::fmt::Write as _;

/// The text of a list of types with their names.
macro_rules! names {
    ($($name:ident)+) => { [$((WidgetType::$name, stringify!($name))),+] };
}
/// The types of parts, by the names that the original's file has for them.
const NAMES: [(WidgetType, &str); 56] = names! {
    WWT_EMPTY WWT_PANEL WWT_INSET WWT_IMGBTN WWT_IMGBTN_2 WWT_ARROWBTN WWT_TEXTBTN WWT_TEXTBTN_2
    WWT_BOOLBTN WWT_IMGTEXTBTN WWT_LABEL WWT_TEXT WWT_MATRIX WWT_FRAME WWT_CAPTION WWT_DEBUGBOX
    WWT_SHADEBOX WWT_DEFSIZEBOX WWT_STICKYBOX WWT_RESIZEBOX WWT_CLOSEBOX WWT_DROPDOWN WWT_EDITBOX
    NWID_HORIZONTAL NWID_HORIZONTAL_LTR NWID_VERTICAL NWID_MATRIX NWID_SPACER NWID_SELECTION
    NWID_LAYER NWID_VIEWPORT NWID_BUTTON_DROPDOWN NWID_HSCROLLBAR NWID_VSCROLLBAR
    NWID_PUSHBUTTON_DROPDOWN WWT_PUSHBTN WWT_PUSHTXTBTN WWT_PUSHIMGBTN WWT_PUSHARROWBTN
    WWT_PUSHIMGTEXTBTN WPT_RESIZE WPT_MINSIZE WPT_MINTEXTLINES WPT_FILL WPT_DATATIP WPT_PADDING
    WPT_PIPSPACE WPT_PIPRATIO WPT_TEXTSTYLE WPT_ALIGNMENT WPT_SCROLLBAR WPT_ASPECT
    WPT_TOOLBARSIZE WPT_FUNCTION WPT_ENDCONTAINER WPT_FUNCTION_RUST
};

fn name(tp: WidgetType) -> &'static str {
    let found = NAMES.iter().find(|(known, _)| *known == tp);
    found.expect("a type of `WidgetType`").1
}

/// Numbers with commas in between.
fn list<const N: usize>(numbers: [i64; N]) -> String {
    numbers.map(|number| number.to_string()).join(",")
}

/// The members that differ from their defaults.
fn named<const N: usize>(members: [(&str, i64, i64); N]) -> String {
    let mut text = String::new();
    for (name, value, default) in members {
        if value != default {
            write!(text, " {name} {value}").expect("a string");
        }
    }
    text
}

/// The text of an attribute, which goes behind that of its widget.
#[expect(
    unsafe_code,
    reason = "reads the member of the part's union that its type selects"
)]
fn attribute(part: &NWidgetPart) -> String {
    // SAFETY, for every arm: `part_functions.rs` stores the member of the part's type.
    let numbers = match part.r#type {
        WidgetType::WPT_DATATIP => {
            // SAFETY: As above.
            let data_tip = unsafe { part.u.data_tip };
            let data = data_tip.data;
            let matrix = data.matrix;
            let mut text = " data".to_owned();
            text += &named([
                ("string", data.string.base().into(), 0),
                ("sprite", data.sprite.into(), 0),
                ("arrow", data.arrow_widget_type.to_underlying().into(), 0),
                (
                    "resizebox",
                    data.resize_widget_type.to_underlying().into(),
                    0,
                ),
                (
                    "alternate",
                    data.alternate_colour.to_underlying().into(),
                    255,
                ),
            ]);
            if (matrix.width, matrix.height) != (0, 0) {
                write!(text, " matrix {}x{}", matrix.width, matrix.height).expect("a string");
            }
            return text + &named([("tip", data_tip.tooltip.base().into(), 0)]);
        }
        WidgetType::WPT_ASPECT => {
            // SAFETY: As above.
            let aspect = unsafe { part.u.aspect };
            return format!(
                " aspect {:.6},{}",
                aspect.ratio,
                aspect.flags.to_underlying()
            );
        }
        WidgetType::WPT_SCROLLBAR => {
            // SAFETY: As above.
            let widget = unsafe { part.u.widget };
            return format!(" scrollbar {}", widget.index);
        }
        WidgetType::WPT_RESIZE
        | WidgetType::WPT_MINSIZE
        | WidgetType::WPT_FILL
        | WidgetType::WPT_TOOLBARSIZE => {
            // SAFETY: As above.
            let xy = unsafe { part.u.xy };
            list([xy.x.into(), xy.y.into()])
        }
        WidgetType::WPT_MINTEXTLINES => {
            // SAFETY: As above.
            let text = unsafe { part.u.text_lines };
            let size = text.size.to_underlying();
            list([text.lines, text.spacing, size].map(i64::from))
        }
        WidgetType::WPT_PADDING => {
            // SAFETY: As above.
            let padding = unsafe { part.u.padding };
            list([padding.left, padding.top, padding.right, padding.bottom].map(i64::from))
        }
        WidgetType::WPT_PIPSPACE | WidgetType::WPT_PIPRATIO => {
            // SAFETY: As above.
            let pip = unsafe { part.u.pip };
            list([pip.pre, pip.inter, pip.post].map(i64::from))
        }
        WidgetType::WPT_TEXTSTYLE => {
            // SAFETY: As above.
            let style = unsafe { part.u.text_style };
            let (colour, size) = (style.colour.to_underlying(), style.size.to_underlying());
            list([colour.into(), size.into()])
        }
        WidgetType::WPT_ALIGNMENT => {
            // SAFETY: As above.
            list([unsafe { part.u.align }.to_underlying().into()])
        }
        other => panic!("{} is no attribute", name(other)),
    };
    let word = name(part.r#type)["WPT_".len()..].to_ascii_lowercase();
    format!(" {word} {numbers}")
}

/// One line for each widget with its attributes, indented by the container.
#[expect(
    unsafe_code,
    reason = "reads the member of the part's union that its type selects"
)]
fn widgets(parts: &[NWidgetPart]) -> String {
    let mut text = String::new();
    let mut depth = 1;
    for part in parts {
        let tp = part.r#type;
        match tp {
            WidgetType::WPT_ENDCONTAINER => {
                depth -= 1;
                continue;
            }
            WidgetType::WPT_FUNCTION | WidgetType::WPT_FUNCTION_RUST => {
                write!(text, "\n{}function", "  ".repeat(depth)).expect("a string");
                continue;
            }
            _ if name(tp).starts_with("WPT_") => {
                text += &attribute(part);
                continue;
            }
            _ => {}
        }
        // SAFETY: What is left are widgets. Both kinds of them, `NWidgetPartWidget` and
        // `NWidgetPartContainer`, begin with a byte and have their ID at the same place.
        let (first, id) = unsafe { (part.u.widget.colour, part.u.widget.index) };
        let first = i64::from(first.to_underlying());
        let start = match tp {
            WidgetType::NWID_HORIZONTAL
            | WidgetType::NWID_HORIZONTAL_LTR
            | WidgetType::NWID_VERTICAL
            | WidgetType::NWID_SPACER => ("flags", first, 0),
            _ => ("colour", first, 255),
        };
        let given = named([start, ("id", id.into(), -1)]);
        write!(text, "\n{}{}{given}", "  ".repeat(depth), name(tp)).expect("a string");
        depth += usize::from(is_container_widget_type(tp));
    }
    text
}

/// The text of a description, as `window_descs.py` prints the original's.
#[expect(unsafe_code, reason = "copies a static description")]
fn text(desc: WindowDescRef) -> String {
    // SAFETY: Nothing changes the description in a test.
    let wd = unsafe { desc.as_ptr().read() };
    // SAFETY: The key is a string literal.
    let key = std::str::from_utf8(unsafe { wd.ini_key.bytes() }).expect("a key in ASCII");
    // SAFETY: Null or a static list.
    let hotkeys = unsafe { wd.hotkeys.as_ref() }.map_or("-", HotkeyListRecord::ini_group);
    format!(
        "class {} parent {} position {} flags {} key {} size {}x{} hotkeys {hotkeys} parts {}{}",
        wd.cls.to_underlying(),
        wd.parent_cls.to_underlying(),
        wd.default_pos.to_underlying(),
        wd.flags.to_underlying(),
        if key.is_empty() { "-" } else { key },
        wd.default_width_trad,
        wd.default_height_trad,
        wd.nwid_part_count,
        widgets(desc.parts()),
    )
}

/// Every ported description is the original's, and stands once in the table, in its order.
#[test]
fn the_descriptions_are_those_of_the_original() {
    let oracle = include_str!("desc-oracle.txt");
    let blocks: HashMap<&str, &str> = oracle
        .split("@@ ")
        .skip(1)
        .map(|block| {
            let (name, lines) = block
                .trim_end()
                .split_once('\n')
                .expect("a block with a name");
            // A checkout of Windows ends lines with "\r\n".
            (name.trim_end(), lines)
        })
        .collect();
    assert_eq!(blocks.len(), 163);

    assert!(RUST_WINDOW_DESCS.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1)));
    for &(file, place, desc) in RUST_WINDOW_DESCS {
        let desc = if (file, place) == ("settings_gui.cpp", 0) {
            &crate::settings_gui::GAME_OPTIONS_DESC_WITH_FONTS
        } else {
            desc
        };
        let name = format!("{file} {place}");
        let block = blocks.get(name.as_str());
        let expected = *block.unwrap_or_else(|| panic!("the original has no {name}"));
        let found = text(desc.desc());
        for (line, (expected, found)) in expected.lines().zip(found.lines()).enumerate() {
            assert_eq!(expected, found, "line {line} of {name}");
        }
        assert_eq!(expected.lines().count(), found.lines().count(), "{name}");
    }
}
