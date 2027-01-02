"""Whether a conflict in a list of rows was resolved as a merge of its rows.

Concurrent ports add and remove rows in the same shared lists, baselines, registries,
CMake file lists and FFI headers, so two ports conflict there although neither touches
the other's rows (#1699, #1442). A row is a whole item of the list, over as many lines
as it takes. Code that is no such row, a row that both sides changed, or that one
changed and the other removed, and a name that both define in two ways are a reviewer's.

`one_name_a_line` writes imports so that each name is a row. rustfmt fills the lines of a
list in braces, and one name more moves every name behind it.
"""

from __future__ import annotations

import re
import subprocess
import tempfile
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from itertools import groupby
from pathlib import Path
from typing import TypeVar

# Optional leading Rust attribute(s) like `#[cfg(...)] ` folded onto the row.
ATTR = r"(?:#\[[^\]]+\] )*"

# What a row defines is its group `key`. Rows are matched with their line breaks and
# indentation folded to one space.
USE = re.compile(
    rf"{ATTR}(?:pub(?:\(crate\))? )?use (?:[\w#]+::)*(?:[\w#]+ as )?(?P<key>[\w#]+);"
)
MODULE = re.compile(rf"{ATTR}(?:pub )?(?P<key>mod \w+);")
DESCRIPTION = re.compile(
    rf'{ATTR}\( ?(?P<key>"\w+\.cpp", \d+), &[\w:]+(?:\[\d+\])?,? ?\),'
)
WINDOW = re.compile(rf"{ATTR}(?P<key>\w+): \w+(?:::\w+)+,")
OPENER = re.compile(
    rf'{ATTR}(?:/// .* )?pub (?P<key>\w+): extern "C" fn\([^;{{}}]*\)(?: -> \w+)?,'
)
INCLUDE = re.compile(r'#include (?P<key>"[^"]+"|<[^>]+>)')
INITIALIZER = re.compile(r"\.(?P<key>\w+) = \[\]\([^{}]*\{.*\},")

# Cross-phase shared lists, baselines, registries, CMake file lists and FFI headers.
KEPT_FIXTURE = re.compile(r"(?P<key>[^|#\s]+\s*\|\s*[^|#\s]+)\s*\|.*")
BASELINE_ROW = re.compile(r"(?P<key>[^|#\s]+)(?:\s*\|.*)?")
SCENARIO_ROW = re.compile(r"(?P<key>[a-z0-9][a-z0-9_-]*)")
PY_MODULE_ROW = re.compile(r"(?P<key>[a-z][a-z0-9_]*),")
PY_SCRIPT_FIELD = re.compile(
    r"(?P<key>[a-z][a-z0-9_]*): (?P<annotation>[^=\n]+) = "
    r"(?:False|True|None|\(\)|\"\"|0|field\(\s*default_factory=dict\s*\))"
)
CMAKE_FILE_ROW = re.compile(
    r"(?P<key>[\w./-]+\.(?:c|cc|cpp|cxx|h|hpp|hh|inc|mm|m|rc|natvis|sq|txt|ini))"
)
FFI_FORBIDDEN = (
    r"(?!(?:return|co_return|delete|throw|case|goto|typedef|using|inline)\b)"
)
FFI_FWD_DECL = re.compile(
    r"(?P<key>(?:struct|class|enum(?:\s+class)?)\s+\w+)(?:\s*:\s*[\w:]+)?;"
)
FFI_EXTERN_VAR = re.compile(r"extern\s+[^;{}*=]*?\b(?P<key>\w+)(?:\[\d*\])?;")
FFI_FN_DECL = re.compile(
    rf"{FFI_FORBIDDEN}(?:(?:const|unsigned|signed|struct|enum|static|extern)\s+)*"
    r"[\w:]+(?:\s*[*&]+|\s+)(?:OPENTTD_RUST_CALL\s+)?(?P<key>\w+)\s*\([^{};=]*\)"
    r"(?:\s*noexcept)?\s*;"
)


@dataclass(frozen=True)
class ListSpec:
    forms: tuple[re.Pattern[str], ...]
    line_based: bool = False
    sorted_output: bool = True
    rust_imports: bool = False
    allow_blank: bool = False
    python_fields: bool = False
    ffi_decls: bool = False


ROWS = {
    "rust/openttd-gui/src/lib.rs": (USE, MODULE, DESCRIPTION, WINDOW),
    "rust/openttd-gui/src/toolbar_gui.rs": (USE,),
    "rust/openttd-kernels/src/gui_api.rs": (USE,),
    "rust/openttd-kernels/src/window_openers.rs": (USE, OPENER),
    "src/rust/window_openers.cpp": (INCLUDE, INITIALIZER),
}
SPECS: dict[str, ListSpec] = {
    "rust/openttd-gui/src/lib.rs": ListSpec(
        ROWS["rust/openttd-gui/src/lib.rs"], rust_imports=True
    ),
    "rust/openttd-gui/src/toolbar_gui.rs": ListSpec(
        ROWS["rust/openttd-gui/src/toolbar_gui.rs"], rust_imports=True
    ),
    "rust/openttd-kernels/src/gui_api.rs": ListSpec(
        ROWS["rust/openttd-kernels/src/gui_api.rs"], rust_imports=True
    ),
    "rust/openttd-kernels/src/window_openers.rs": ListSpec(
        ROWS["rust/openttd-kernels/src/window_openers.rs"], rust_imports=True
    ),
    "src/rust/window_openers.cpp": ListSpec(ROWS["src/rust/window_openers.cpp"]),
    "tools/kept-fixture-exports.txt": ListSpec((KEPT_FIXTURE,), line_based=True),
    "tools/uncalled-export-baseline.txt": ListSpec((BASELINE_ROW,), line_based=True),
    "tools/uncalled-free-function-baseline.txt": ListSpec(
        (BASELINE_ROW,), line_based=True
    ),
    "tools/uncalled-function-baseline.txt": ListSpec((BASELINE_ROW,), line_based=True),
    "tools/orphan-export-baseline.txt": ListSpec((BASELINE_ROW,), line_based=True),
    "tools/rebound-callee-baseline.txt": ListSpec((BASELINE_ROW,), line_based=True),
    "tools/simulation/memory-check.txt": ListSpec(
        (SCENARIO_ROW,), line_based=True, sorted_output=False
    ),
    "tools/simulation/memcheck.txt": ListSpec(
        (SCENARIO_ROW,), line_based=True, sorted_output=False
    ),
    "tools/simulation/registry.py": ListSpec(
        (PY_MODULE_ROW,), line_based=True, sorted_output=False
    ),
    "tools/simulation/gui.py": ListSpec(
        (PY_SCRIPT_FIELD,), sorted_output=False, python_fields=True
    ),
    "tools/migration/windows-abi.cpp": ListSpec(
        (INCLUDE,), line_based=True, sorted_output=False
    ),
}
CMAKE_SPEC = ListSpec((CMAKE_FILE_ROW,), line_based=True, sorted_output=False)
FFI_SPEC = ListSpec(
    (INCLUDE, FFI_FWD_DECL, FFI_EXTERN_VAR, FFI_FN_DECL),
    sorted_output=False,
    allow_blank=True,
    ffi_decls=True,
)
# The style `diff3` shows what both sides started from.
STARTS = tuple(re.compile(rf"{re.escape(c)}{{7}}(?: .*)?") for c in "<|=>")


Value = TypeVar("Value")
Row = tuple[str, ...]  # Its lines.


def spec_for(path: str) -> ListSpec | None:
    """List specification for `path`, or None if `path` is not a known row list."""
    if path in SPECS:
        return SPECS[path]
    if path == "src/CMakeLists.txt" or (
        path.startswith("src/") and path.endswith("/CMakeLists.txt")
    ):
        return CMAKE_SPEC
    if path.startswith("src/rust/") and path.endswith("_ffi.h"):
        return FFI_SPEC
    return None


def _line_rows(
    lines: Iterable[str], forms: tuple[re.Pattern[str], ...]
) -> dict[str, Row]:
    found: dict[str, Row] = {}
    for line in lines:
        stripped = line.strip()
        if not stripped:
            raise ValueError("blank line in line-based list")
        match = next((m for form in forms if (m := form.fullmatch(stripped))), None)
        if match is None or match["key"] in found:
            raise ValueError(f"no row of its own: {stripped}")
        found[match["key"]] = (line,)
    return found


def _pending_prefix(held: list[str], line: str) -> bool:
    stripped = line.lstrip()
    if stripped.startswith(("//", "#[")):
        return True
    if stripped.startswith("/*") and "*/" not in stripped:
        return True
    text = " ".join(part.strip() for part in held)
    if text.count("/*") > text.count("*/"):
        return True
    if (
        held
        and held[0].lstrip().startswith("#[")
        and text.count("[") != text.count("]")
    ):
        return True
    return False


def _annotation_is_single_type(annotation: str) -> bool:
    """Reject multi-parameter clauses like `int, names: str` at bracket depth 0."""
    depth = 0
    for char in annotation:
        if char in "([":
            depth += 1
        elif char in ")]":
            depth -= 1
            if depth < 0:
                return False
        elif depth == 0 and char in ",:":
            return False
    return depth == 0


def in_script_class(seen: list[str]) -> bool:
    """Whether the current position in `tools/simulation/gui.py` lies directly
    inside `class Script:` (not in any other class or function)."""
    for line in reversed(seen):
        stripped = line.strip()
        if not stripped or stripped.startswith(("#", "@")):
            continue
        if not line[0].isspace():
            return stripped == "class Script:" or stripped.startswith("class Script(")
    return False


def _python_field_rows(
    lines: Iterable[str], forms: tuple[re.Pattern[str], ...]
) -> dict[str, Row]:
    found: dict[str, Row] = {}
    prefix: list[str] = []
    decl: list[str] = []
    for line in lines:
        if not decl:
            if not (line.startswith("    ") and not line[4:5].isspace()):
                raise ValueError(f"not a 4-space Script field: {line.strip()}")
            if line.lstrip().startswith("#"):
                prefix.append(line)
                continue
        elif not line.startswith("    "):
            raise ValueError(f"not a Script field continuation: {line.strip()}")
        decl.append(line)
        text = " ".join(part.strip() for part in decl)
        if any(text.count(a) != text.count(b) for a, b in ("()", "{}", "[]")):
            continue
        match = next((m for form in forms if (m := form.fullmatch(text))), None)
        if (
            match is None
            or not _annotation_is_single_type(match["annotation"])
            or match["key"] in found
        ):
            raise ValueError(f"no row of its own: {text}")
        found[match["key"]] = (*prefix, *decl)
        prefix, decl = [], []
    if prefix or decl:
        raise ValueError(f"part of a row: {' '.join([*prefix, *decl]).strip()}")
    return found


def _ffi_doc_prefix(line: str, stripped: str, in_block: bool) -> tuple[bool, bool]:
    """Return `(is_doc_line, next_in_block)` for a line before an FFI declaration."""
    if in_block:
        if "*/" not in stripped:
            return True, True
        if not stripped.endswith("*/"):
            raise ValueError(f"code after block comment: {stripped}")
        return True, False
    if line[0].isspace():
        raise ValueError(f"indented line in FFI list: {stripped}")
    if stripped.startswith("///"):
        return True, False
    if stripped.startswith("/**"):
        if "*/" not in stripped:
            return True, True
        if not stripped.endswith("*/"):
            raise ValueError(f"code after doc comment: {stripped}")
        return True, False
    return False, False


def _match_row(
    text: str, forms: tuple[re.Pattern[str], ...], found: dict[str, Row]
) -> str:
    match = next((m for form in forms if (m := form.fullmatch(text))), None)
    if match is None or match["key"] in found:
        raise ValueError(f"no row of its own: {text}")
    return match["key"]


def _ffi_rows(
    lines: Iterable[str], forms: tuple[re.Pattern[str], ...]
) -> dict[str, Row]:
    """Top-level unindented C/C++ FFI declarations with doc comments validated
    separately from declaration lines (never swallowing inline bodies or `#ifdef`)."""
    found: dict[str, Row] = {}
    prefix: list[str] = []
    decl: list[str] = []
    in_block = False
    for line in lines:
        stripped = line.strip()
        if not decl and not in_block and not stripped:
            if prefix:
                raise ValueError("blank line after doc comment")
            continue
        if not decl:
            is_doc, in_block = _ffi_doc_prefix(line, stripped, in_block)
            if is_doc:
                prefix.append(line)
                continue
        if (
            "{" in stripped
            or "}" in stripped
            or (
                stripped.startswith("#")
                and (decl or not stripped.startswith("#include "))
            )
        ):
            raise ValueError(f"non-declaration in FFI list: {stripped}")
        decl.append(line)
        text = " ".join(part.strip() for part in decl)
        if not (
            (stripped.startswith("#include ") and len(decl) == 1)
            or stripped.endswith(";")
        ) or any(text.count(a) != text.count(b) for a, b in ("()", "{}", "[]")):
            continue
        found[_match_row(text, forms, found)] = (*prefix, *decl)
        prefix, decl = [], []
    if prefix or decl or in_block:
        raise ValueError(f"part of a row: {' '.join([*prefix, *decl]).strip()}")
    return found


def rows(lines: Iterable[str], forms: tuple[re.Pattern[str], ...]) -> dict[str, Row]:
    """The rows by what they define; ValueError if the lines are anything else."""
    found: dict[str, Row] = {}
    held: list[str] = []
    for line in lines:
        held.append(line)
        if _pending_prefix(held, line):
            continue
        text = " ".join(part.strip() for part in held)
        is_include = line.lstrip().startswith("#include ")
        if not is_include and not line.rstrip().endswith((",", ";")):
            continue
        if any(text.count(a) != text.count(b) for a, b in ("()", "{}", "[]")):
            continue
        found[_match_row(text, forms, found)] = tuple(held)
        held = []
    if held:
        raise ValueError(f"part of a row: {' '.join(held).strip()}")
    return found


def spec_rows(lines: Iterable[str], spec: ListSpec) -> dict[str, Row]:
    """Parse `lines` using `spec`'s list syntax."""
    if spec.line_based:
        return _line_rows(lines, spec.forms)
    if spec.python_fields:
        return _python_field_rows(lines, spec.forms)
    if spec.ffi_decls:
        return _ffi_rows(lines, spec.forms)
    return rows(lines, spec.forms)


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
    spec = spec_for(path)
    if spec is None or not spec.rust_imports:
        return True
    try:
        ours, start, theirs, resolved = map(declared, texts)
        return merged(ours, start, theirs) == resolved
    except ValueError:
        return False


def merged_rows(path: str, texts: list[str]) -> bool:
    """Whether the last of the four files of `merges_items` is the merge of one of the
    lists, row by row where the sides conflict, however each file wraps its imports."""
    spec = spec_for(path)
    if spec is None or not merges_items(path, texts):
        return False
    if spec.rust_imports:
        texts = [one_name_a_line(text) for text in texts]
    left = conflicted(*texts[:3]).splitlines()
    return keeps_all(path, left, texts[3].splitlines())


def owns_next(
    line: str, *, line_based: bool = False, python_fields: bool = False
) -> bool:
    """Whether the line is an attribute or a comment, which belongs to the row after it."""
    if line_based:
        return False
    stripped = line.strip()
    if python_fields:
        return stripped.startswith("#")
    return stripped.startswith(("#[", "//", "/**")) or stripped.endswith("*/")


def _consume_conflict(
    resolved: list[str], end: int, needed: int, allow_blank: bool
) -> int:
    if not allow_blank:
        return end + needed
    at, seen = end, 0
    while at < len(resolved) and seen < needed:
        if resolved[at].strip():
            seen += 1
        at += 1
    return at


def keeps_all(path: str, left: list[str], resolved: list[str]) -> bool:
    """Whether `resolved`, the lines of the whole file, is `left` with the merge of the rows
    in place of each conflict, and nothing else."""
    spec = spec_for(path)
    if spec is None:
        return False
    at = 0
    seen_lines: list[str] = []
    try:
        for before, parts in sections(left):
            end = at + len(before)
            owned = (
                parts
                and before
                and owns_next(
                    before[-1],
                    line_based=spec.line_based,
                    python_fields=spec.python_fields,
                )
            )
            if owned or resolved[at:end] != before:
                return False
            seen_lines.extend(before)
            at = end
            if parts:
                if spec.python_fields and not in_script_class(seen_lines):
                    return False
                both = merged(*(spec_rows(part, spec) for part in parts))
                needed = sum(map(len, both.values()))
                at = _consume_conflict(resolved, end, needed, spec.allow_blank)
                if spec_rows(resolved[end:at], spec) != both:
                    return False
    except ValueError:
        return False
    return at == len(resolved)
