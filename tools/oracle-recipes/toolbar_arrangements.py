"""Print which buttons the original's toolbars show at each width.

gdb runs this file on the reference build, whose debug information is complete, stops at
`main` and calls `GetButtonArrangement` of both containers on objects that hold only what it
reads: the width of the widest button, the number of spacers and the widths of the panels.
"""

import importlib
import os
from typing import Any

# Only gdb's own Python has this module.
gdb: Any = importlib.import_module("gdb")

SMALLEST_X = 22  # The width of the widest button.
SPACERS = 6
PANELS = (130, 97)  # The text panel and the date panel.
MAIN_BUTTONS = range(13, 22)
EDITOR_ROWS = 22  # `lengthof(arrange_switch)`
EDITOR_ALL = 19  # `lengthof(arrange_all)`


def value(expression: str) -> Any:
    return gdb.parse_and_eval(expression)


def container(kind: str) -> str:
    """The address of an object of a class, all zero, as an expression of that type."""
    size = gdb.lookup_type(kind).sizeof
    address = int(value(f"((void *(*)(unsigned long, unsigned long))calloc)(1, {size})"))
    # gdb calls a virtual function through the table, as the game does.
    table = f"(long)&'vtable for {kind}' + 16"
    gdb.execute(f"set var *(long *){address} = {table}")
    pointer = f"(({kind} *){address})"
    gdb.execute(f"set var {pointer}->smallest_x = {SMALLEST_X}")
    gdb.execute(f"set var {pointer}->spacers = {SPACERS}")
    return pointer


def arrangement(pointer: str, width: int) -> str:
    """The number of buttons and spacers, the width that is left, and the row."""
    out = int(value("((void *(*)(unsigned long, unsigned long))calloc)(4, 4)"))
    gdb.execute(f"set var *(unsigned int *){out} = {width}")
    counts = ", ".join(f"*(unsigned int *){out + 4 * place}" for place in range(4))
    row = value(f"{pointer}->GetButtonArrangement({counts})")
    left, visible, buttons, spacers = (
        int(value(f"((unsigned int *){out})[{place}]")) for place in range(4)
    )
    names = " ".join(str(int(row[place])) for place in range(visible))
    return f"buttons {buttons} spacers {spacers} width {left} row {names}"


gdb.execute("set pagination off")
gdb.execute("tbreak main")
gdb.execute("run")
MODES = ("TB_NORMAL", "TB_UPPER", "TB_LOWER")
lines = []
main = container("NWidgetMainToolbarContainer")
editor = container("NWidgetScenarioToolbarContainer")
for place, panel in enumerate(PANELS):
    gdb.execute(f"set var {editor}->panel_widths._M_elems[{place}] = {panel}")

full = (EDITOR_ALL - 2) * SMALLEST_X + sum(PANELS)
small = (EDITOR_ROWS - 2) * SMALLEST_X // 2 + PANELS[1]
for mode, name in enumerate(MODES):
    gdb.execute(f"set var 'toolbar_gui.cpp'::_toolbar_mode = (ToolbarMode){mode}")
    # The widest toolbar with so many buttons, and one pixel less than the next number needs.
    for buttons in MAIN_BUTTONS:
        for width in ((buttons - 1) * SMALLEST_X + 1, buttons * SMALLEST_X):
            row = arrangement(main, width)
            lines.append(f"main {name} {width} {row}")
    for width in (full + 1, full, full - 1, small + 1, small, small - 1):
        row = arrangement(editor, width)
        lines.append(f"editor {name} {width} {row}")

with open(os.environ["OPENTTD_CAPTURED"], "w", encoding="ascii") as captured:
    captured.write("".join(f"{line}\n" for line in lines))
gdb.execute("kill")
