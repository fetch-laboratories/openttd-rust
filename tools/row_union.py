"""Whether a conflict in a list of rows was resolved as a merge of its rows.

Every port of a window adds rows to the same few lists, so two ports conflict there
although neither touches the other's rows (#1699). Their order says nothing, so rows put
in their sorted places are as safe as one side after the other, and a row that one side
removed and the other left alone goes, as it does where no neighbour changed. A row is a
whole item of the list, over as many lines as it takes. Code that is no such row, a row
that both sides changed, or that one changed and the other removed, and a name that both
define in two ways are a reviewer's.

`one_name_a_line` writes imports so that each name is a row. rustfmt fills the lines of a
list in braces, and one name more moves every name behind it.
"""

from __future__ import annotations

import re
import subprocess
import tempfile
from collections.abc import Iterable, Iterator
from itertools import groupby
from pathlib import Path
from typing import TypeVar

# What a row defines is its group `key`. Rows are matched with their line breaks and
# indentation folded to one space.
USE = re.compile(
    r"(?:pub(?:\(crate\))? )?use (?:[\w#]+::)*(?:[\w#]+ as )?(?P<key>[\w#]+);"
)
MODULE = re.compile(r"(?:pub )?(?P<key>mod \w+);")
DESCRIPTION = re.compile(r'\( ?(?P<key>"\w+\.cpp", \d+), &[\w:]+(?:\[\d+\])?,? ?\),')
WINDOW = re.compile(r"(?P<key>\w+): \w+(?:::\w+)+,")
OPENER = re.compile(
    r'(?:/// .* )?pub (?P<key>\w+): extern "C" fn\([^;{}]*\)(?: -> \w+)?,'
)
INITIALIZER = re.compile(r"\.(?P<key>\w+) = \[\]\([^{}]*\{.*\},")
ROWS = {
    "rust/openttd-gui/src/lib.rs": (USE, MODULE, DESCRIPTION, WINDOW),
    "rust/openttd-gui/src/toolbar_gui.rs": (USE,),
    "rust/openttd-kernels/src/gui_api.rs": (USE,),
    "rust/openttd-kernels/src/window_openers.rs": (USE, OPENER),
    "src/rust/window_openers.cpp": (INITIALIZER,),
}
# The style `diff3` shows what both sides started from.
STARTS = tuple(re.compile(rf"{re.escape(c)}{{7}}(?: .*)?") for c in "<|=>")


Value = TypeVar("Value")
Row = tuple[str, ...]  # Its lines.


def rows(lines: Iterable[str], forms: tuple[re.Pattern[str], ...]) -> dict[str, Row]:
    """The rows by what they define; ValueError if the lines are anything else."""
    found: dict[str, Row] = {}
    held: list[str] = []
    for line in lines:
        held.append(line)
        text = " ".join(part.strip() for part in held)
        documentation = line.lstrip().startswith("//")
        if documentation or not line.rstrip().endswith((",", ";")):
            continue
        if any(text.count(a) != text.count(b) for a, b in ("()", "{}", "[]")):
            continue
        match = next((m for form in forms if (m := form.fullmatch(text))), None)
        if match is None or match["key"] in found:
            raise ValueError(f"no row of its own: {text}")
        found[match["key"]] = tuple(held)
        held = []
    if held:
        raise ValueError(f"part of a row: {' '.join(held).strip()}")
    return found


def sections(lines: list[str]) -> Iterator[tuple[list[str], list[list[str]]]]:
    """The lines before each conflict, and its three sections: ours, the start of both,
    theirs. What follows the last conflict comes with no sections."""
    before: list[str] = []
    parts: list[list[str]] = []
    for line in lines:
        if STARTS[len(parts) % 4].fullmatch(line):
            if len(parts) < 3:
                parts.append([])
                continue
            yield before, parts
            before, parts = [], []
        elif parts:
            parts[-1].append(line)
        else:
            before.append(line)
    if parts:
        raise ValueError("a conflict without its end")
    yield before, []


def names_of(tree: str) -> list[str]:
    """The paths of a `use`, without its braces."""
    prefix, brace, rest = tree.partition("{")
    if not brace:
        if not re.fullmatch(r"[\w#:]+(?: as [\w#]+)?|[\w#:]+::\*", tree):
            raise ValueError(f"no import: {tree}")
        return [tree]
    if not rest.endswith("}"):
        raise ValueError(f"no import: {tree}")
    names, part, depth = [], "", 0
    for char in rest[:-1] + ",":
        depth += (char == "{") - (char == "}")
        if char == "," and not depth:
            names += names_of(part.strip()) if part.strip() else []
            part = ""
        else:
            part += char
    # `a::{self as b}` is `a as b`.
    return [
        re.sub(r"::self\b", "", prefix + name)
        if name.split()[0] == "self"
        else prefix + name
        for name in names
    ]


IMPORT_START = re.compile(r"(?:pub(?:\(crate\))? )?use ")
IMPORT = re.compile(r"(?P<head>(?:pub(?:\(crate\))? )?use )(?P<tree>[^;]*);")


Item = tuple[
    str, Row
]  # The path of an import, or "", and its lines with its attributes.


def items(text: str) -> Iterator[Item]:
    """The Rust file as its lines, with each import of its top level split into a line for
    each name; the attributes before an import, or a line, are with it."""
    attributes: Row = ()
    statement: list[str] = []
    for line in text.splitlines():
        # An attribute may take several lines.
        inside = "".join(attributes).count("[") != "".join(attributes).count("]")
        if not statement and (inside or line.startswith("#[")):
            attributes += (line,)
            continue
        if not statement and not IMPORT_START.match(line):
            yield "", (*attributes, line)
            attributes = ()
            continue
        statement.append(line.strip())
        if not line.endswith(";"):
            continue
        whole = " ".join(statement)
        match = IMPORT.fullmatch(whole)
        if match is None or "//" in whole:
            raise ValueError(f"an import that is not understood: {whole}")
        for name in names_of(match["tree"]):
            yield name, (*attributes, f"{match['head']}{name};")
        attributes, statement = (), []
    if statement:
        raise ValueError(f"an import without its end: {' '.join(statement)}")
    if attributes:
        yield "", attributes


def one_name_a_line(text: str) -> str:
    """The Rust file with each import of its top level as a line of its own, sorted in each
    run of imports."""
    out: list[str] = []
    for imported, group in groupby(items(text), key=lambda item: bool(item[0])):
        for _, lines in sorted(group) if imported else group:
            out += [f"{line}\n" for line in lines]
    return "".join(out)


def conflicted(ours: str, start: str, theirs: str) -> str:
    """Git's merge of the three texts, with the conflicts it leaves in the style `diff3`."""
    with tempfile.TemporaryDirectory() as directory:
        paths = [Path(directory, name) for name in ("ours", "start", "theirs")]
        for path, text in zip(paths, (ours, start, theirs), strict=True):
            path.write_text(text)
        merged = subprocess.run(
            ["git", "merge-file", "-p", "--diff3", *map(str, paths)],
            capture_output=True,
            text=True,
        )
    if merged.returncode < 0 or merged.returncode > 127:
        raise RuntimeError(f"git merge-file failed: {merged.stderr.strip()}")
    return merged.stdout


def merged(
    ours: dict[str, Value], start: dict[str, Value], theirs: dict[str, Value]
) -> dict[str, Value]:
    """What both sides made of the rows; ValueError if both changed one."""
    result = {}
    for key in ours | start | theirs:
        mine, before, other = (rows.get(key) for rows in (ours, start, theirs))
        if before is None:
            clash = None not in (mine, other) and mine != other
        else:
            clash = before not in (mine, other) and (mine, other) != (None, None)
        if clash:
            raise ValueError(f"both sides changed {key}")
        kept = other if mine == before else mine
        if kept is not None:
            result[key] = kept
    return result


def declared(text: str) -> dict[str, Row]:
    """The imports and modules of a file by what they define, with their attributes. A
    change of an import moves it, and the attribute of one may stand before a conflict, so
    the lines in conflict do not show either."""
    found: dict[str, Row] = {}
    for _, lines in items(text):
        match = USE.fullmatch(lines[-1]) or MODULE.fullmatch(lines[-1])
        if match and found.setdefault(match["key"], lines) is not lines:
            raise ValueError(f"two items with one name: {match['key']}")
    return found


def merges_items(path: str, texts: list[str]) -> bool:
    """Whether the imports and modules of the last of the four files, ours, the start of
    both, theirs and the resolution, are the merge of those of the others, wherever in the
    file they stand."""
    if not path.endswith(".rs"):
        return True
    try:
        ours, start, theirs, resolved = map(declared, texts)
        return merged(ours, start, theirs) == resolved
    except ValueError:
        return False


def merged_rows(path: str, texts: list[str]) -> bool:
    """Whether the last of the four files of `merges_items` is the merge of one of the
    lists, row by row where the sides conflict, however each file wraps its imports."""
    if not merges_items(path, texts):
        return False
    if path.endswith(".rs"):
        texts = [one_name_a_line(text) for text in texts]
    left = conflicted(*texts[:3]).splitlines()
    return keeps_all(path, left, texts[3].splitlines())


def owns_next(line: str) -> bool:
    """Whether the line is an attribute or a comment, which belongs to the row after it."""
    return line.lstrip().startswith(("#[", "//"))


def keeps_all(path: str, left: list[str], resolved: list[str]) -> bool:
    """Whether `resolved`, the lines of the whole file, is `left` with the merge of the rows
    in place of each conflict, and nothing else."""
    forms = ROWS[path]
    at = 0
    try:
        for before, parts in sections(left):
            end = at + len(before)
            owned = parts and before and owns_next(before[-1])
            if owned or resolved[at:end] != before:
                return False
            at = end
            if parts:
                both = merged(*(rows(part, forms) for part in parts))
                at += sum(map(len, both.values()))
                if rows(resolved[end:at], forms) != both:
                    return False
    except ValueError:
        return False
    return at == len(resolved)
