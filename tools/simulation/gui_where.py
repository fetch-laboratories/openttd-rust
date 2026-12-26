"""Print the open windows of the original at each step of a `gui-*` script.

gdb runs this file, not the harness: `python3 -m tools.simulation.gui NAME --where`
starts the game below gdb, which stops it where the input library begins a step and reads
the windows from the memory of the reference build, whose debug information is complete.
Lines go to the file that `OPENTTD_GUI_WHERE` names.
"""

import importlib
import os
from collections.abc import Iterator
from typing import IO, Any, Protocol

# Only gdb's own Python has this module.
gdb: Any = importlib.import_module("gdb")


class Value(Protocol):
    """A `gdb.Value`: an object in the memory of the game."""

    dynamic_type: Any

    def __getitem__(self, member: str) -> "Value": ...
    def __add__(self, elements: int) -> "Value": ...
    def __int__(self) -> int: ...
    def cast(self, to: object) -> "Value": ...
    def dereference(self) -> "Value": ...


# What the input library calls when a step begins (`exports.rs`).
STEP_FUNCTION = "openttd_gui_input_step"


def listed_windows() -> Iterator[Value]:
    """The windows of `_z_windows`, a `std::list`, from the front one to the back one."""
    end = gdb.parse_and_eval("_z_windows")["_M_impl"]["_M_node"]
    element = gdb.lookup_type("Window").pointer().pointer()
    node = end["_M_prev"]
    while node != end.address:
        window = (node + 1).cast(element).dereference()
        if window != 0:  # A window that was closed leaves its place empty.
            yield window.dereference()
        node = node["_M_prev"]


def widgets(window: Value) -> Iterator[tuple[int, Value]]:
    """The widgets with an ID, of `widget_lookup`, a `std::map`, in the order of the IDs."""
    tree = window["widget_lookup"]["_M_t"]["_M_impl"]
    element = gdb.lookup_type("std::pair<int const, NWidgetBase*>").pointer()

    def below(node: Value) -> Iterator[tuple[int, Value]]:
        if node != 0:
            yield from below(node["_M_left"])
            entry = (node + 1).cast(element).dereference()
            yield int(entry["first"]), entry["second"].dereference()
            yield from below(node["_M_right"])

    yield from below(tree["_M_header"]["_M_parent"])


def area(left: int, top: int, width: int, height: int) -> str:
    middle = f"{left + width // 2},{top + height // 2}"
    return f"{width}x{height} at {left},{top}, middle {middle}"


def describe(window: Value) -> Iterator[str]:
    left, top = int(window["left"]), int(window["top"])
    size = int(window["width"]), int(window["height"])
    kind = window.dynamic_type.name
    number = int(window["window_number"]["value"])
    yield (f"  {kind} {number} ({window['window_class']}): {area(left, top, *size)}")
    for number, widget in widgets(window):
        width, height = int(widget["current_x"]), int(widget["current_y"])
        if width and height:  # A widget on a hidden plane has no size.
            x, y = left + int(widget["pos_x"]), top + int(widget["pos_y"])
            yield f"    {number} {widget['type']}: {area(x, y, width, height)}"


class StepBegins(gdb.Breakpoint):
    def __init__(self, out: IO[str]) -> None:
        super().__init__(STEP_FUNCTION, internal=True)
        self.out = out

    def stop(self) -> bool:
        print(f"mark {int(gdb.parse_and_eval('$edi'))}", file=self.out)
        for window in listed_windows():
            print(*describe(window), sep="\n", file=self.out)
        return False


for setting in ("pagination off", "breakpoint pending on", "startup-with-shell off"):
    gdb.execute(f"set {setting}")
with open(os.environ["OPENTTD_GUI_WHERE"], "w") as places:
    StepBegins(places)
    gdb.execute("run")
