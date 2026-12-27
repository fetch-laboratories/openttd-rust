/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The buttons that the toolbars show at every number of buttons, in every mode, compared with
//! those of the original, which `toolbar-oracle.txt` holds. The scenarios have one width of the
//! screen, and so only some of the rows.

use super::{ButtonArrangement, main_arrangement, scenario_arrangement};
use crate::toolbar_gui::ToolbarMode;

/// The text of an arrangement, as the original's is captured.
fn text(arrangement: &ButtonArrangement) -> String {
    let ButtonArrangement {
        row,
        button_count,
        spacer_count,
        width,
    } = arrangement;
    let row: Vec<String> = row.iter().map(ToString::to_string).collect();
    let row = row.join(" ");
    format!("buttons {button_count} spacers {spacer_count} width {width} row {row}")
}

#[test]
fn the_toolbars_show_the_buttons_of_the_original() {
    let oracle = include_str!("toolbar-oracle.txt");
    let mut compared = 0;
    for line in oracle.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.splitn(4, ' ');
        let mut field = || fields.next().expect("a line of the capture");
        let (toolbar, mode, width, expected) = (field(), field(), field(), field());
        let mode = match mode {
            "TB_NORMAL" => ToolbarMode::TB_NORMAL,
            "TB_UPPER" => ToolbarMode::TB_UPPER,
            "TB_LOWER" => ToolbarMode::TB_LOWER,
            other => panic!("no mode {other}"),
        };
        let width = width.parse().expect("a width");
        let found = match toolbar {
            "main" => main_arrangement(width, 22, 6, mode),
            "editor" => scenario_arrangement(width, 22, 6, mode, [130, 97]),
            other => panic!("no toolbar {other}"),
        };
        assert_eq!(text(&found), expected, "{toolbar} {mode:?} {width}");
        compared += 1;
    }
    assert_eq!(compared, 72);
}
