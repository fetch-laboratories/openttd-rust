"""Print every window description of the original, with its widget parts.

gdb runs this file on the reference build, whose debug information is complete, and stops
at `main`: the descriptions have entered themselves in `_window_descs` by then, and no
game starts. `rust/openttd-gui/src/desc_text.rs` prints the Rust descriptions in the same form.
"""

import importlib
import os
import struct
from typing import Any

# Only gdb's own Python has this module.
gdb: Any = importlib.import_module("gdb")

PART = 32  # sizeof(NWidgetPart): the type at 0, the union at 8.
CONTAINERS = {
    *("NWID_HORIZONTAL", "NWID_HORIZONTAL_LTR", "NWID_VERTICAL", "NWID_MATRIX"),
    *("WWT_PANEL", "WWT_FRAME", "WWT_INSET", "NWID_SELECTION", "NWID_LAYER"),
}
# The types whose function stores container flags where the others have a colour.
FLAGGED = {"NWID_HORIZONTAL", "NWID_HORIZONTAL_LTR", "NWID_VERTICAL", "NWID_SPACER"}


def named(**members: object) -> str:
    """The members that differ from their defaults."""
    defaults = {"colour": 255, "alternate": 255, "id": -1, "matrix": "0x0"}
    return "".join(
        f" {name} {value}"
        for name, value in members.items()
        if value != defaults.get(name, 0)
    )


def attribute(kind: str, data: bytes) -> str:
    """An attribute of the widget before it: the member of the union that the type selects."""
    x, y = struct.unpack_from("<ii", data)
    if kind == "WPT_DATATIP":
        fields = struct.unpack_from("<IIBBBxIII", data)
        string, sprite, arrow, resize, alternate, columns, rows, tip = fields
        matrix = f"{columns}x{rows}"
        return " data" + named(
            string=string,
            sprite=sprite,
            arrow=arrow,
            resizebox=resize,
            alternate=alternate,
            matrix=matrix,
            tip=tip,
        )
    if kind == "WPT_ASPECT":
        return f" aspect {struct.unpack_from('<f', data)[0]:.6f},{data[4]}"
    if kind == "WPT_SCROLLBAR":
        return f" scrollbar {y}"
    numbers = {
        "WPT_RESIZE": (x, y),
        "WPT_MINSIZE": (x, y),
        "WPT_FILL": (x, y),
        "WPT_TOOLBARSIZE": (x, y),
        "WPT_MINTEXTLINES": data[:3],
        "WPT_PADDING": data[:4],
        "WPT_PIPSPACE": data[:3],
        "WPT_PIPRATIO": data[:3],
        "WPT_TEXTSTYLE": struct.unpack_from("<HB", data),
        "WPT_ALIGNMENT": data[:1],
    }[kind]
    return f" {kind[4:].lower()} {','.join(map(str, numbers))}"


def widgets(parts: list[tuple[str, bytes]]) -> list[str]:
    """One line for each widget with its attributes, indented by the container."""
    lines: list[str] = []
    depth = 1
    for kind, data in parts:
        if kind == "WPT_ENDCONTAINER":
            depth -= 1
        elif kind == "WPT_FUNCTION":
            lines.append("  " * depth + "function")
        elif kind.startswith("WPT_"):
            lines[-1] += attribute(kind, data)
        else:
            first, number = data[0], struct.unpack_from("<i", data, 4)[0]
            start = (
                named(flags=first, id=number)
                if kind in FLAGGED
                else named(colour=first, id=number)
            )
            lines.append("  " * depth + kind + start)
            depth += kind in CONTAINERS
    return lines


gdb.execute("set pagination off")
gdb.execute("tbreak main")
gdb.execute("run")
kinds = {field.enumval: field.name for field in gdb.lookup_type("WidgetType").fields()}
registry = gdb.parse_and_eval("*_window_descs")["_M_impl"]
start = registry["_M_start"]
blocks: dict[str, list[str]] = {}
for index in range(int(registry["_M_finish"] - start)):
    desc = start[index].dereference()
    location = desc["source_location"]["_M_impl"].dereference()
    file = location["_M_file_name"].string().rpartition("src/")[2]
    span = desc["nwid_parts"]
    count = int(span["_M_extent"]["_M_extent_value"])
    memory = bytes(
        gdb.selected_inferior().read_memory(int(span["_M_ptr"]), PART * count)
    )
    parts = [
        (kinds[memory[at]], memory[at + 8 : at + PART])
        for at in range(0, len(memory), PART)
    ]
    hotkeys, key = desc["hotkeys"], desc["ini_key"]
    words = {
        "class": int(desc["cls"]),
        "parent": int(desc["parent_cls"]),
        "position": int(desc["default_pos"]),
        "flags": int(desc["flags"]["data"]),
        "key": key["_M_str"].string(length=int(key["_M_len"])) or "-",
        "size": f"{int(desc['default_width_trad'])}x{int(desc['default_height_trad'])}",
        "hotkeys": hotkeys["ini_group"]["_M_dataplus"]["_M_p"].string()
        if int(hotkeys)
        else "-",
        "parts": count,
    }
    head = " ".join(f"{name} {value}" for name, value in words.items())
    # The descriptions of one file enter themselves in the order of the file.
    blocks.setdefault(file, []).append("\n".join([head, *widgets(parts)]))
with open(os.environ["OPENTTD_CAPTURED"], "w") as out:
    for file, described in sorted(blocks.items()):
        for number, block in enumerate(described):
            print(f"@@ {file} {number}\n{block}", file=out)
gdb.execute("kill")
