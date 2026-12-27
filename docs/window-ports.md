# Porting a window

For the owners of the windows that are still C++ (#1508 to #1519). How a Rust window works stands in the `//!` docs of [`window/rust_window.rs`](../rust/openttd-kernels/src/window/rust_window.rs); read them first. The examples are [`viewport_gui.rs`](../rust/openttd-kernels/src/viewport_gui.rs), a simple window, and [`signs_gui.rs`](../rust/openttd-kernels/src/signs_gui.rs), one with a list, a scrollbar, an edit box, a timer and a hotkey.

## Steps

1. **Scenario first.** Add a `gui-*` script ([windows](rust-migration.md#windows-gui-)) and pass it while the window is C++ in both games. It can merge as a PR of its own.
   - Open the window by its real button and by its hotkey. Use every widget once, every sort order up and down, the filter, the wheel and the scrollbar, the smallest and a larger size, right to left if it draws text beside icons, what its timer changes, and closing it with a child open.
   - Keep it to about 40 steps, and name each command it must send.
   - Take positions from `python3 -m tools.simulation.gui NAME --where`, then look at every image.
   - A record ends the game at 512 MiB, about 400 whole screens. Leave the game paused where you can, above all while a view follows a vehicle.
2. **Description.** Copy the parts in the original's order and indentation, under `#[rustfmt::skip]`, with the functions of `widget/part_functions.rs`. `NWidget` and `SetPadding` have a name there for each of their forms. Import the widget IDs from `widgets`; the build writes them from `src/widgets/*.h`. Add the row to `RUST_WINDOW_DESCS` (`window/desc.rs`): source file, place among the descriptions of that file, description. Then run `cargo test -p openttd-kernels --lib window::desc_text`, which names the first line that differs from the original's. A window with a `HotkeyList` gets it by `.with_hotkeys(..)`.
3. **State.** Plain values go in a `Cell`, everything else in a `WindowCell`. Use no `RefCell`, and store no widget, no scrollbar and no `WindowRef`. A `GUIList` holds IDs and not pointers. A `QueryString` needs no cell. A timer is an `IntervalTimer<Self>` or `TimeoutTimer<Self>` in the struct, made in the first closure of `new_window`.
4. **Callbacks,** in the original's order. A call of the base class becomes `w.base_...`. A base class that several windows share, such as `PickerWindow`, becomes a struct that the window holds, with functions that take `w`.
5. **Clicks.** Take a position or an ID out of the closure, then act on it.
6. **Callers.** Delete the rows of `window_openers.rs` for the functions you port. Leave an inline function of the original's name for callers that are C++, over an export. Turn each cast to the window's class into `with_state`.
7. **Fail first.** One wrong widget, one wrong sort order and one missing repaint must each fail the scenario. Do not push them.

## Easy to miss

- **Order in the constructor.** What stands before `FinishInitNested` in the original stays before it: the call measures every widget, through the window's own callbacks.
- **`OnInvalidateData` without GUI scope** can run on the game thread, during a command. Keep the original's split between the two scopes.
- **A description that is deleted without a row** in `RUST_WINDOW_DESCS` fails `WindowDesc - number` in `src/tests/test_window_desc.cpp`: both kinds together stay 163.
- **A file ported in parts** needs nothing special: the C++ descriptions left in it keep the original's numbers.
- **A list can name what is deleted.** A command deletes at once, and the list is rebuilt at the next paint; a click or `OnInit` may come before. Look up with `get_if_valid` there.
- **The first caller of an unused helper** makes its `expect(dead_code)` fail under Clippy. Delete the attribute and its cleanup record in the same commit.
- **Preferences.** `windows.cfg` needs no code: it reads and writes the descriptions of both languages by their key.
