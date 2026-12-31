# Porting a window

For the owners of the windows that are still C++ (#1509 to #1519). How a Rust window works stands in the `//!` docs of [`window/rust_window.rs`](../rust/openttd-kernels/src/window/rust_window.rs); read them first. The examples are [`viewport_gui.rs`](../rust/openttd-gui/src/viewport_gui.rs), a simple window, and [`signs_gui.rs`](../rust/openttd-gui/src/signs_gui.rs), one with a list, a scrollbar, an edit box, a timer and a hotkey.

## Two crates

A window goes in `rust/openttd-gui/src/`, in a file named after the original's. That crate depends on `openttd-kernels`, the core, which holds the window system and all else. The core cannot import a window.

- **What a window needs of the core** it imports from [`gui_api.rs`](../rust/openttd-kernels/src/gui_api.rs), or from the module itself where that is public. If it is missing there, make the item `pub` where it is defined and add its row. There and in the other lists that every port edits (`ROWS` in `tools/row_union.py`) an import names one item (`pub use crate::a::B;`), so that two ports do not conflict over the wrapping; `python3 tools/shared_lists.py` writes them so. Mark a row of `record_accessors!` `@public`. Clippy then asks a public function for `#[must_use]`, `# Panics` or `# Errors`.
- **What the core calls in a window** is a field of `RustWindows` ([`window/installed.rs`](../rust/openttd-kernels/src/window/installed.rs)), with a function of the original's name beside it for the callers.
- **What several windows share** (a list, a timer, an edit box, the items of drop-down lists, a service table, a shared record) stays in the core.

## Steps

1. **Scenario first.** Follow [evidence](porting.md#evidence): extend the owner's `gui-*` script ([windows](rust-migration.md#windows-gui-)) when the window has none yet, reuse existing saves, and pass it while the window is C++ in both games. It can merge as a PR of its own.
   - Open the window by its real button and by its hotkey. Use every widget once, every sort order up and down, the filter, the wheel and the scrollbar, the smallest and a larger size, right to left if it draws text beside icons, what its timer changes, and closing it with a child open.
   - Keep it to about 40 steps, and name each command it must send.
   - A choice in a drop-down list counts four rounds after the click. With Ctrl, hold the button until then: `with_ctrl(hold(label, x, y, 8))`. `carry` holds the button from the drop-down button into the list.
   - Take positions from `python3 -m tools.simulation.gui NAME --where`, then look at every image.
   - A record ends the game at 512 MiB, about 400 whole screens. Leave the game paused where you can, above all while a view follows a vehicle.
2. **Description.** Copy the parts in the original's order and indentation, under `#[rustfmt::skip]`, with the functions of `widget/part_functions.rs`. `NWidget` and `SetPadding` have a name there for each of their forms. Import the widget IDs from `widgets`; the build writes them from `src/widgets/*.h`. Add the row to `RUST_WINDOW_DESCS` (`rust/openttd-gui/src/lib.rs`): source file, place among the descriptions of that file, description. Then run `cargo test -p openttd-gui`, which names the first line that differs from the original's. A window with a `HotkeyList` gets it by `.with_hotkeys(..)`.
3. **State.** Plain values go in a `Cell`, everything else in a `WindowCell`. Use no `RefCell`, and store no widget, no scrollbar and no `WindowRef`. A `GUIList` holds IDs and not pointers. A `QueryString` needs no cell. A timer is an `IntervalTimer<Self>` or `TimeoutTimer<Self>` in the struct, made in the first closure of `new_window`; one of the calendar is a `WindowCalendarTimer<Self>`.
4. **Widget classes.** A class that the file derives from `NWidgetCustom` becomes a struct with `CustomWidgetClass` ([`widget/custom.rs`](../rust/openttd-kernels/src/widget/custom.rs)); a part of `nwidget_function` makes the widget. The example is [`toolbar_gui/arrangement.rs`](../rust/openttd-gui/src/toolbar_gui/arrangement.rs).
5. **Callbacks,** in the original's order. A call of the base class becomes `w.base_...`. A base class that several windows share, such as `PickerWindow` ([`picker_gui.rs`](../rust/openttd-gui/src/picker_gui.rs)), becomes a struct that the window holds, with functions that take `w`. One whose derived classes override only a few of its functions stays one window, generic over a trait with those functions: `TextfileWindow` ([`textfile_gui.rs`](../rust/openttd-gui/src/textfile_gui.rs)) and `CargoGraph`.
6. **Clicks.** Take a position or an ID out of the closure, then act on it.
7. **Callers.** For each function you port, move its row from `window_openers.rs` to `RustWindows` if the core calls it, and keep its wrapper; otherwise delete both. Windows of Rust call each other directly. Leave an inline function of the original's name for callers that are C++, over an export. Turn each cast to the window's class into `with_state`.
8. **Fail first.** One wrong widget, one wrong sort order and one missing repaint must each fail the scenario. Do not push them.

## Easy to miss

- **Order in the constructor.** What stands before `FinishInitNested` in the original stays before it: the call measures every widget, through the window's own callbacks.
- **`OnInvalidateData` without GUI scope** can run on the game thread, during a command. Keep the original's split between the two scopes.
- **A description that is deleted without a row** in `RUST_WINDOW_DESCS` fails `WindowDesc - number` in `src/tests/test_window_desc.cpp`: both kinds together stay 163.
- **The callback of a command** (`CcBuildWagon`) goes in the core module named after the original's file, as `cc_*`. In `callbacks!` ([`network_command.rs`](../rust/openttd-kernels/src/network_command.rs)) take `native` off its row, and keep the row at its place: the index goes over the network. If it opens a window, it calls the opener of the core. While C++ still posts with it, C++ finds the index by the function's address: keep its declaration, with a body of `NOT_REACHED()` in `src/network/network_command.cpp`. Keep both also when no C++ command names it any more: there it holds its place in the tuple, which goes when the last C++ window no longer posts.
- **A static of the original that only keeps storage** is a `GameState<Vec<..>>` used with `take` and `put`. Name it in `ORIGINAL_STATICS` (`tools/code-standards-inventory.py`).
- **A file ported in parts** needs nothing special: the C++ descriptions left in it keep the original's numbers.
- **A list can name what is deleted.** A command deletes at once, and the list is rebuilt at the next paint; a click or `OnInit` may come before. Look up with `get_if_valid` there.
- **A drop-down list that another window builds.** `show_drop_down_list` takes a list built in Rust, and `ShowDropDownList` one built in C++; neither takes the other's. A builder need not wait for its C++ callers if they only show the list: the Rust function that builds *and shows* it takes any window as its parent, and C++ calls it through an inline face over one export (`DisplayVehicleSortDropDown` in `engine_gui.h`). Rust windows call the builder.
- **What the C++ window called last.** Run `tools/orphan-exports.py` once the C++ body is gone, and delete each member, export and declaration that it names. It goes by the name of a member, so it can also name one of another class that only a fixture calls: that one goes too, and the fixture calls the export.
- **The first caller of an unused helper** makes its `expect(dead_code)` fail under Clippy. Delete the attribute and its cleanup record in the same commit.
- **Unit tests.** Window behaviour is observed through `gui-*` scenarios ([evidence](porting.md#evidence)), not mock-based window unit tests; restrict new Rust unit tests to pure/stateless logic in their own file (for repairing existing window tests, `install_windows` and `test-kit` helpers live at the end of `gui_api.rs`).
- **Preferences.** `windows.cfg` needs no code: it reads and writes the descriptions of both languages by their key.
