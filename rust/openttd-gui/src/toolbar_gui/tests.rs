/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sounds of the toolbars. The scenarios run without sound.

use super::{
    MainToolbarWindow, ScenarioEditorToolbarWindow, TOOLB_NORMAL_DESC, TOOLB_SCEN_DESC,
    WID_TE_SAVE, WID_TN_SAVE, toolbar_pause_click,
};
use openttd_kernels::gui_api::{
    IntervalTimer, WidgetID, WindowRef, beeps_of, install_pausing, install_windows, new_window,
    pause_mode, set_game_mode,
};
use openttd_kernels::openttd::GameMode;

/// The main toolbar.
fn main_toolbar() -> WindowRef {
    new_window(
        &TOOLB_NORMAL_DESC,
        |w| MainToolbarWindow {
            _refresh_interval: IntervalTimer::new(w, 30, |_, _, _| {}),
        },
        |_, _| {},
    )
}

/// Choose an entry that no save menu has, so that nothing but the window itself acts.
fn choose(w: WindowRef, widget: WidgetID) {
    w.on_dropdown_select(widget, 99, -1);
}

/// `OnDropdownSelect` (`toolbar_gui.cpp`): the editor's toolbar beeps after the choice, by the
/// setting for clicks, and the main one does not.
#[test]
fn only_the_editor_beeps_after_a_choice() {
    install_windows(640, 480);
    let main = main_toolbar();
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

/// `ToolbarPauseClick` (`toolbar_gui.cpp`): the command that pauses or unpauses the game is
/// followed by the beep of a confirmation, by the setting for confirmations alone.
#[test]
fn the_pause_button_confirms_with_a_beep() {
    install_windows(640, 480);
    install_pausing();
    set_game_mode(GameMode::GM_NORMAL);
    let main = main_toolbar();

    for (click, confirm) in [(false, false), (false, true), (true, false), (true, true)] {
        let was_running = pause_mode().none();
        let beeps = beeps_of(click, confirm, || {
            toolbar_pause_click(main);
        });
        assert_eq!(beeps, confirm.into());
        assert_ne!(pause_mode().none(), was_running);
    }
}
