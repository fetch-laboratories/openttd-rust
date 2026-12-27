/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sounds of the menus. The scenarios run without sound.

use super::{
    MainToolbarWindow, ScenarioEditorToolbarWindow, TOOLB_NORMAL_DESC, TOOLB_SCEN_DESC,
    WID_TE_SAVE, WID_TN_SAVE,
};
use openttd_kernels::gui_api::{
    IntervalTimer, WidgetID, WindowRef, beeps_of, install_windows, new_window, set_game_mode,
};
use openttd_kernels::openttd::GameMode;

/// Choose an entry that no save menu has, so that nothing but the window itself acts.
fn choose(w: WindowRef, widget: WidgetID) {
    w.on_dropdown_select(widget, 99, -1);
}

/// `OnDropdownSelect` (`toolbar_gui.cpp`): the editor's toolbar beeps after the choice, by the
/// setting for clicks, and the main one does not.
#[test]
fn only_the_editor_beeps_after_a_choice() {
    install_windows(640, 480);
    let main = new_window(
        &TOOLB_NORMAL_DESC,
        |w| MainToolbarWindow {
            _refresh_interval: IntervalTimer::new(w, 30, |_, _, _| {}),
        },
        |_, _| {},
    );
    let editor = new_window(
        &TOOLB_SCEN_DESC,
        |w| ScenarioEditorToolbarWindow {
            _refresh_interval: IntervalTimer::new(w, 30, |_, _, _| {}),
        },
        |_, _| {},
    );

    for (click, confirm) in [(false, true), (true, false)] {
        set_game_mode(GameMode::GM_NORMAL);
        assert_eq!(beeps_of(click, confirm, || choose(main, WID_TN_SAVE)), 0);
        set_game_mode(GameMode::GM_EDITOR);
        let beeps = beeps_of(click, confirm, || choose(editor, WID_TE_SAVE));
        assert_eq!(beeps, click.into());
    }
}
