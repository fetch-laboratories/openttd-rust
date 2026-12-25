#!/usr/bin/env python3
"""Reject Rust exports/declarations without production C++ users (#564).

A reference inside an out-of-class member definition does not count when that
member has an explicit template instantiation and no caller: its definition,
declarations and instantiations are not callers (#856). --report-uncalled lists
exports whose only references sit in any uncalled member; script API members
count as called, through their generated Squirrel bindings. The check enforces
that list against tools/uncalled-export-baseline.txt, which only shrinks: each
row names the owner issue that retires the fixture calling those members (#737).

Free functions get the same treatment: a file-scope definition with no
`Class::` qualifier is uncalled when its name appears nowhere but as the name
of its own definition heads and in declarations, in any tracked C++ or
Objective-C++ file under src/ or tools/ (tests and consoles included), in a src/ `.ini` table, or
as a call (`Name(`) in a tools/ Python file, which may embed a console's C++. --report-uncalled lists
those, and those that only tests and tools call. An export whose only production
references sit in uncalled free functions is a row in
tools/uncalled-function-baseline.txt, which follows the member baseline's rules.

An uncalled free function is itself refused: deleting a function's last caller
deletes the function too (docs/porting.md, callees and shared accessors). Each
one that stands uncalled is a row in tools/uncalled-free-function-baseline.txt,
which follows the member baseline's rules. Two kinds are exempt: the
`CheckAbi_*` service-table completeness checks, which src/tests/service_tables.cpp
calls by token pasting where the scan cannot see the name, and the entries the
platform calls by name.

An export whose only C++ user is a native fixture that #736's classification keeps
is not an orphan; it leaves with that fixture (docs/porting.md, callees and shared
accessors). tools/kept-fixture-exports.txt lists each such export with its fixture
and the issue that retires the fixture. A listed export counts as used only while
its fixture still names it.

Permanent ABI layout check exports in PERMANENT_ABI_EXPORTS are exempt from
`no production user` only while declared in their required boundary header and
referenced outside declarations in at least one listed ABI probe source.
"""

import argparse
import bisect
import re
import subprocess
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from functools import cache, partial
from pathlib import Path
from typing import NamedTuple

import baseline_ratchet
import stacked_base
import vcs
from code_lines import RUST_EXPORT, without_comments
from code_lines import persist as persist_masks

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "tools/orphan-export-baseline.txt"
UNCALLED = "tools/uncalled-export-baseline.txt"
UNCALLED_FUNCTIONS = "tools/uncalled-function-baseline.txt"
UNCALLED_FREE = "tools/uncalled-free-function-baseline.txt"
# Called by name from outside C++: Windows starts the program at WinMain.
ENTRY_POINTS = {"WinMain"}
# src/tests/service_tables.cpp calls each CheckAbi_<unit> by token pasting.
ABI_CHECK = re.compile(r"CheckAbi_\w+")
# Functions and exports without a caller that the scan first saw in #1471, so the
# base's lists lack them; once merged, the lists hold them and this holds nothing.
FIRST_SEEN = {
    "AB",
    "openttd_rust_station_rect_before_add_tile_abi",
    "openttd_rust_vehicle_needs_automatic_service_abi",
    "openttd_rust_vehicle_needs_renew_abi",
    "openttd_rust_vehicle_needs_service_abi",
}
# These name functions in their own words and tests, not to call them.
OWN_FILES = ("tools/orphan-exports.py", "tools/test-orphan-exports.py")
KEPT_FIXTURES = "tools/kept-fixture-exports.txt"
# Permanent ABI layout check infrastructure: exempt from "no production user"
# only while declared in its boundary header and used by an ABI probe source.
PERMANENT_ABI_EXPORTS: dict[str, tuple[str, tuple[str, ...]]] = {
    "openttd_rust_abi_layout_named": (
        "src/rust/abi_ffi.h",
        ("src/tests/abi_layout.hpp", "tools/migration/windows-abi.cpp"),
    ),
}
# Neither defines functions this fork calls by name: vendored code, and the
# script API, whose Squirrel bindings are generated.
NO_FREE_DEFINITIONS = ("src/3rdparty/", "src/script/api/", "src/tests/")
# What may stand before a free function's name: types, templates, pointers.
FREE_PREFIX = re.compile(r"[\w:<>,\s*&\[\]]*")
FREE_SUFFIX = re.compile(r"\s*(?:(?:const|noexcept|override|final)\b\s*|->[^;{}()=]+)*")
BRACES = re.compile(r"[;{}]")
# Non-macro preprocessor directives and body-less #define guards (e.g. header
# guards before the first declaration), including backslash continuations.
# #define replacement bodies are kept so macro callers stay detected.
_DIRECTIVE_TEXT = r"[^\n\\]*(?:\\(?!\r?\n)[^\n\\]*)*"
NON_MACRO_DIRECTIVE = re.compile(
    r"(?m)^[ \t]*#[ \t]*"
    r"(?:(?:include(?:_next)?|ifndef|ifdef|if|elif|else|endif|pragma|error|warning|undef|line)\b"
    rf"{_DIRECTIVE_TEXT}(?:\\\r?\n{_DIRECTIVE_TEXT})*"
    r"|define[ \t]+[A-Za-z_]\w*[ \t]*(?:\\\r?\n[ \t]*)*"
    r"|(?:\\\r?\n[ \t]*)*)(?<!\\)\r?$"
)
# Control statements, and the program entry, which the runtime calls.
NOT_FUNCTIONS = {"if", "for", "while", "switch", "catch", "return", "sizeof", "main"}
NAME = r"openttd_rust_\w+"
DECLARATION = re.compile(
    rf'(?m)^[ \t]*(?:extern\s+"C"\s+)?(?!return\b|else\b)'
    rf"[\w:<>]+[\w:<> \t*&]*[\s*&]({NAME})\s*\([^;{{}}]*\)\s*(?:noexcept\s*)?;"
)
# A declaration anywhere a statement may start, including after `{` or `;` on one
# line and with its return type on the line before the name.
FIXTURE_DECLARATION = re.compile(
    rf'(?m)(?:^|(?<=[;{{}}]))[ \t]*(?:extern\s+"C"\s+)?(?!return\b|else\b)'
    rf"[\w:<>]+[\w:<> \t*&]*?[\s*&]+({NAME})\s*\([^;{{}}]*\)\s*(?:noexcept\s*)?;"
)
# `Class::Member(` heading a definition; the body's braces are matched below.
MEMBER_HEAD = re.compile(r"\b(\w+)::(\w+)\s*(?:<[^;(){}]*>\s*)?\(")
QUALIFIERS = re.compile(r"\s*(?:(?:const|noexcept|override|final)\b\s*)*")
INSTANTIATION = re.compile(r"(?<![\w<])template\s+(?!<)[^;{}]*;")
INSTANTIATED = re.compile(r"(?<![\w<])template\s+(?!<)[^;{}]*?\b(\w+)\s*<[^;{}]*>\s*\(")
# A C++ function that only gives an export's integer its C++ type: a use of
# openttd_rust_X is a use of openttd_rust_X_abi.
WRAPPER = re.compile(
    rf"\binline\s+[\w:<>]+[\s*&]+({NAME})\s*\([^;{{}}]*\)\s*(?:noexcept\s*)?"
    r"\{[^{}]*\b\1_abi\s*\([^{}]*\}"
)
CONDITIONAL = re.compile(r"(?m)^[ \t]*#[ \t]*(if|ifdef|ifndef|elif|else|endif)\b")
CALL_FREE = ("return", "co_return", "throw", "delete", "else", "case", "goto")


def closing(source: str, start: int, opening: str, closing_char: str) -> int:
    """Index just past the bracket matching the one at start, or -1."""
    depth = 0
    for bracket in PAIRS[opening + closing_char].finditer(source, start):
        if bracket[0] == opening:
            depth += 1
        else:
            depth -= 1
            if depth == 0:
                return bracket.end()
    return -1


PAIRS = {pair: re.compile(f"[{re.escape(pair)}]") for pair in ("()", "{}")}


def statement_uses(source: str, names: set[str]) -> Iterator[tuple[str, str]]:
    """Each use of one of names in source with its statement: the text after one
    `;`, `{` or `}` up to and with the next."""
    found = [m for m in WORD.finditer(source) if m[0] in names] if names else []
    if not found:
        return
    ends = [m.end() for m in re.finditer(r"[;{}]", source)]
    for match in found:
        index = bisect.bisect_right(ends, match.start())
        start = ends[index - 1] if index else 0
        end = ends[index] if index < len(ends) else len(source)
        yield match[0], source[start:end]


WORD = re.compile(r"\w+")


@cache
def member_definitions(source: str) -> tuple[tuple[str, str, int, int, int], ...]:
    """Each out-of-class definition: owner, member, head start, body start, body end.

    Kept for the run: the checks ask for the same sources several times."""
    found = []
    for match in MEMBER_HEAD.finditer(source):
        owner, member = match.groups()
        if member == owner or member == "operator":
            continue
        end = closing(source, match.end() - 1, "(", ")")
        if end < 0:
            continue
        qualifiers = QUALIFIERS.match(source, end)
        body = qualifiers.end() if qualifiers else end
        if source.startswith("{", body):
            end = closing(source, body, "{", "}")
            found.append((owner, member, match.start(), body, end))
    return tuple(found)


DECLARES_TYPED = re.compile(
    r"\s*(?:template\s*<[^;{}]*>\s*)?([\w:<>,\s*&]*\w[\w:<>,\s*&]*?)[\s*&]"
    r"([A-Za-z_]\w*)\s*\([^;{}]*\)[\w\s=]*;\s*"
)
DECLARES_UNTYPED = re.compile(
    r"\s*(?:template\s*<[^;{}]*>\s*)?([\w:<>,\s*&]+?)[\s*&]"
    r"([A-Za-z_]\w*)\s*\([^;{}]*\)[\w\s=]*;\s*"
)


def declares(statement: str, member: str, typed: bool = False) -> bool:
    """A declaration statement names a type before the member and calls nothing.

    With typed, a word must precede the name: whitespace alone satisfies the
    member form, which would read an unqualified call such as `\n\tName(x);`
    as a declaration. A type ends in neither `<` nor `<<` and closes no
    angle bracket it did not open, so a call after an operator, such as
    `out << Name(x);` or `in >> Name(x);`, is not one, while a shift inside a
    template argument, as in `std::array<int, 1 << 2> Name();`, still is.
    """
    if "(" not in statement or not statement.rstrip().endswith(";"):
        return False
    words = statement.split()
    # The patterns below are slow on a long statement, and fail these first.
    if words[0] in CALL_FREE or not re.search(rf"\b{member}\s*\(", statement):
        return False
    pattern = DECLARES_TYPED if typed else DECLARES_UNTYPED
    found = pattern.fullmatch(statement)
    return (
        found is not None
        and found[2] == member
        and not found[1].rstrip(" \t\n*&").endswith("<")
        and found[1].count(">") <= found[1].count("<")
    )


def free_head(text: str) -> str | None:
    """The name a free function definition's head declares, or None.

    A type must precede the unqualified name, and only qualifiers may follow
    its parameter list; `Class::Member(`, macros, initializers and control
    statements are not free function heads.
    """
    if "(" not in text or "=" in text.split("(", 1)[0]:
        return None
    opening = text.index("(")
    named = re.search(r"(?<![\w:~])([A-Za-z_]\w*)\s*$", text[:opening])
    if named is None or named[1] in NOT_FUNCTIONS:
        return None
    prefix = text[: named.start()]
    if not re.search(r"\w", prefix) or not re.search(r"[\s*&]$", prefix):
        return None
    if FREE_PREFIX.fullmatch(prefix) is None:
        return None
    end = closing(text, opening, "(", ")")
    if end < 0 or FREE_SUFFIX.fullmatch(text, end) is None:
        return None
    return named[1]


def first_branches(source: str) -> str:
    """The source with each `#elif` and `#else` branch blanked, lines kept: two
    branches may open a brace that one line after them closes."""
    kept, position, depth, dropped = [], 0, 0, 0
    for directive in CONDITIONAL.finditer(source):
        word = directive[1]
        depth += word in ("if", "ifdef", "ifndef")
        starts = word in ("elif", "else") and not dropped
        if starts:
            kept.append(source[position : directive.start()])
            position, dropped = directive.start(), depth
        elif word == "endif" and dropped == depth:
            branch = source[position : directive.start()]
            kept.append(re.sub(r"[^\n]", " ", branch))
            position, dropped = directive.start(), 0
        depth -= word == "endif"
    return "".join(kept) + source[position:]


@cache
def free_definitions(source: str) -> tuple[tuple[str, int, int, int], ...]:
    """Each file-scope free function definition: name, head start, body start, body end.

    Namespace and `extern` blocks are file scope; the bodies of classes,
    functions and initializers are skipped whole, so members and lambdas are
    not free functions. Preprocessor lines are not part of a head. Raises
    ValueError on a brace that never closes, which would hide what follows it.
    """
    try:
        return _free_definitions(source)
    except ValueError:
        return _free_definitions(first_branches(source))


def _free_definitions(source: str) -> tuple[tuple[str, int, int, int], ...]:
    found = []
    head = 0
    index = 0
    while (match := BRACES.search(source, index)) is not None:
        index = match.end()
        if match[0] != "{":
            head = index
            continue
        text = re.sub(r"(?m)^[ \t]*#.*$", "", source[head : match.start()])
        if re.fullmatch(r"\s*(?:namespace\b[\w\s:]*|extern\s*\S*\s*)", text):
            head = index
            continue
        end = closing(source, match.start(), "{", "}")
        if end < 0:
            line = source.count("\n", 0, match.start()) + 1
            raise ValueError(f"line {line}: this brace never closes")
        name = free_head(text)
        if name is not None:
            start = head + len(text) - len(text.lstrip())
            found.append((name, start, match.start(), end))
        head = index = end
    return tuple(found)


def free_uses(sources: dict[str, str], names: set[str]) -> dict[str, set[str]]:
    """For each name, the files that use it outside definition heads and declarations."""
    used: dict[str, set[str]] = {}
    for path, source in sources.items():
        raw = path.endswith((".ini", ".py"))
        if path.endswith(".py"):
            called = re.findall(r"\b(\w+)\s*\(", source)
            for name in names.intersection(called):
                used.setdefault(name, set()).add(path)
            continue
        if not raw:
            for name, start, body, _ in free_definitions(source):
                own = re.search(rf"\b{name}\s*\(", source[start:body])
                if own is not None:
                    at = start + own.start()
                    source = source[:at] + " " * len(name) + source[at + len(name) :]
            source = NON_MACRO_DIRECTIVE.sub("", source)
        for name, statement in statement_uses(source, names):
            if path not in used.get(name, ()) and (
                raw or not declares(statement, name, typed=True)
            ):
                used.setdefault(name, set()).add(path)
    return used


def production_cpp(path: str) -> bool:
    """A C++ source under src/ that is not a test."""
    return (
        path.startswith("src/")
        and not path.startswith("src/tests/")
        and not path.endswith((".ini", ".py"))
    )


def free_function_sites(sources: dict[str, str]) -> dict[str, str]:
    """Each free function src/ defines, with its first definition's `path:line`."""
    defined: dict[str, str] = {}
    for path, source in sources.items():
        if (
            not production_cpp(path)
            or path.startswith(NO_FREE_DEFINITIONS)
            or path.endswith(".mm")
        ):
            continue
        for name, start, _, _ in free_definitions(source):
            line = source.count("\n", 0, start) + 1
            defined.setdefault(name, f"{path}:{line}")
    return defined


@cache
def declared(source: str) -> tuple[tuple[str, ...], str]:
    """The exports a source declares, and the source without those declarations.

    Kept for the run, and no pattern runs on a source that names no export: the
    scans ask for each source several times and few of them name one."""
    if "openttd_rust_" not in source:
        return (), source
    return tuple(DECLARATION.findall(source)), DECLARATION.sub("", source)


@cache
def unwrapped(source: str) -> tuple[frozenset[str], str]:
    """The names of a source's WRAPPERs, and the source without them."""
    if "_abi" not in source:
        return frozenset(), source
    return frozenset(found[1] for found in WRAPPER.finditer(source)), WRAPPER.sub(
        "", source
    )


def exports_held_by(sources: dict[str, str], uncalled: set[str]) -> dict[str, set[str]]:
    """Exports whose production references all sit inside the uncalled functions."""
    held: dict[str, set[str]] = {}
    before, after, wrappers = set(), set(), set()
    for path, source in sources.items():
        if not production_cpp(path):
            continue
        found, source = unwrapped(declared(source)[1])
        wrappers |= found
        before.update(re.findall(NAME, source))
        for name, start, _, end in reversed(free_definitions(source)):
            if name in uncalled:
                for export in re.findall(NAME, source[start:end]):
                    held.setdefault(export, set()).add(name)
                source = source[:start] + " " * (end - start) + source[end:]
        after.update(re.findall(NAME, source))
    return {
        f"{name}_abi" if name in wrappers else name: held[name]
        for name in before - after
        if name in held
    }


def uncalled_free_functions(
    files: dict[str, str],
) -> tuple[dict[str, str], dict[str, str], dict[str, set[str]]]:
    """Uncalled free functions, those only tests and tools call, and held exports.

    The first two map a function to its definition's `path:line`; the third maps
    each export whose production references all sit inside uncalled free
    functions to those functions.
    """
    sources = {
        path: (
            text
            if path.endswith((".ini", ".py"))
            else re.sub(
                r"\bextern\s+(?=\w)", "", without_comments(text, path, strings=True)
            )
        )
        for path, text in files.items()
        if path.startswith(("src/", "tools/"))
        and Path(path).suffix in {".cpp", ".h", ".hpp", ".inc", ".mm", ".ini", ".py"}
        and not path.startswith("src/3rdparty/")
        and path not in OWN_FILES
    }
    for path, source in sources.items():
        if not path.endswith((".ini", ".py")):
            try:
                free_definitions(source)
            except ValueError as error:
                raise ValueError(f"{path}: {error}") from error
    defined = free_function_sites(sources)
    used = free_uses(sources, set(defined))
    production = {
        name
        for name, paths in used.items()
        if any(p.startswith("src/") and not p.startswith("src/tests/") for p in paths)
    }
    uncalled = {name: where for name, where in defined.items() if name not in used}
    test_only = {
        name: where
        for name, where in defined.items()
        if name in used and name not in production
    }
    exports = exports_held_by(sources, set(uncalled))
    return uncalled, test_only, exports


def member_uses(sources: dict[str, str]) -> set[str]:
    """Identifiers outside definition heads, declarations and instantiations."""
    members = {
        definition[1]
        for source in sources.values()
        for definition in member_definitions(source)
    }
    used: set[str] = set()
    for source in sources.values():
        # A name another file already uses needs no second look.
        sought = members.difference(used).intersection(WORD.findall(source))
        if not sought:
            continue
        source = INSTANTIATION.sub(";", source)
        for _, _, start, body, _ in member_definitions(source):
            source = source[:start] + " " * (body - start) + source[body:]
        for name, statement in statement_uses(source, sought):
            if name not in used and not declares(statement, name):
                used.add(name)
    return used


def without_uncalled_members(
    source: str, uncalled: set[str], owners: dict[str, set[str]]
) -> str:
    """Blank out definitions of uncalled members, noting each hidden reference."""
    for owner, member, start, _, end in reversed(member_definitions(source)):
        if member in uncalled and end > 0:
            for name in re.findall(NAME, source[start:end]):
                owners.setdefault(name, set()).add(f"{owner}::{member}")
            source = source[:start] + " " * (end - start) + source[end:]
    return source


@dataclass(frozen=True)
class KeptFixture:
    """An export whose only user is a kept native fixture, and the issue retiring it."""

    export: str
    fixture: str
    owner: str


def kept_fixtures(text: str) -> tuple[KeptFixture, ...]:
    """Rows of `export | fixture | owner issue`; `#` starts a comment line."""
    rows = []
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            export, fixture, owner = (part.strip() for part in line.split(" | "))
            rows.append(KeptFixture(export, fixture, owner))
    return tuple(rows)


def kept_fixture_file() -> tuple[KeptFixture, ...]:
    path = ROOT / KEPT_FIXTURES
    return kept_fixtures(path.read_text()) if path.exists() else ()


def _fixture_references(files: dict[str, str], path: str) -> set[str]:
    """Export names used (not merely declared) in a fixture or probe source."""
    fixture = without_comments(files.get(path, ""), path, strings=True)
    fixture = re.sub(r'\bextern\s+"C"\s*\{', ";", fixture)
    fixture = FIXTURE_DECLARATION.sub("", re.sub(r"\bextern\s+(?=\w)", "", fixture))
    return set(re.findall(NAME, fixture))


def apply_kept_fixtures(
    result: dict[str, set[str]], files: dict[str, str], kept: tuple[KeptFixture, ...]
) -> None:
    """Clear each listed export whose kept fixture still uses it; flag stale rows.

    A declaration in the fixture is not a use: it is stripped as the production
    scan strips declarations.
    """
    for row in kept:
        if not re.search(r"#\d+", row.owner):
            result[f"kept fixture row names no owner issue | {row.export}"] = set()
        elif row.export not in _fixture_references(files, row.fixture):
            result[f"kept fixture no longer uses its export | {row.export}"] = set()
        else:
            result.pop(f"no production user | {row.export}", None)


def apply_permanent_abi_exports(
    result: dict[str, set[str]], prepared: "PreparedScan", files: dict[str, str]
) -> None:
    """Exempt permanent ABI exports only while declared in their header and probed."""
    for name, (header, probes) in PERMANENT_ABI_EXPORTS.items():
        key = f"no production user | {name}"
        if key not in result:
            continue
        declared_in_header = name in DECLARATION.findall(
            prepared.sources.get(header, "")
        )
        probed = any(name in _fixture_references(files, probe) for probe in probes)
        if declared_in_header and probed:
            result.pop(key, None)


def _extra_fixture_files(
    files: dict[str, str], kept: tuple[KeptFixture, ...]
) -> dict[str, str]:
    """Load kept fixtures and ABI probes absent from the narrow src/ and rust/ set."""
    paths = [row.fixture for row in kept]
    paths += [probe for _, probes in PERMANENT_ABI_EXPORTS.values() for probe in probes]
    return {
        path: (ROOT / path).read_text(errors="replace")
        for path in paths
        if path not in files and (ROOT / path).is_file()
    }


def violations(
    files: dict[str, str], broad: bool = False, kept: tuple[KeptFixture, ...] = ()
) -> set[str]:
    return set(scan(files, broad, kept))


def gate_violations(files: dict[str, str], kept: tuple[KeptFixture, ...]) -> set[str]:
    """The gate's violations over its src/ and rust/ input, with fixtures and ABI probes.

    The ratchet reads src/ and rust/ only; a kept fixture or ABI probe outside them,
    such as tools/migration/windows-abi.cpp, is read from the tree so its uses count.
    """
    return violations({**files, **_extra_fixture_files(files, kept)}, kept=kept)


class PreparedScan(NamedTuple):
    exports: set[str]
    sources: dict[str, str]
    used: set[str]
    defined: set[str]
    instantiated: set[str]


def _scan_prepared(
    prepared: PreparedScan,
    files: dict[str, str],
    broad: bool = False,
    kept: tuple[KeptFixture, ...] = (),
) -> dict[str, set[str]]:
    declarations, boundary_declarations, references = set(), set(), set()
    wrappers: set[str] = set()
    uncalled_members = (
        prepared.defined if broad else prepared.defined & prepared.instantiated
    ) - prepared.used
    owners: dict[str, set[str]] = {}
    for path, source in prepared.sources.items():
        found, source = declared(source)
        declarations.update(found)
        if path.startswith("src/rust/"):
            boundary_declarations.update(found)
        found, source = unwrapped(source)
        wrappers |= found
        if not path.startswith("src/script/api/"):
            source = without_uncalled_members(source, uncalled_members, owners)
        references.update(re.findall(NAME, source))
    # A wrapper no member holds is a free function, which its own check judges.
    held = wrappers & (owners.keys() - references)
    references |= {f"{name}_abi" for name in wrappers - held}
    owners |= {f"{name}_abi": owners[name] for name in held}
    result = {
        f"no declaration | {name}": set() for name in prepared.exports - declarations
    }
    for name in prepared.exports | boundary_declarations:
        if name not in references:
            result[f"no production user | {name}"] = owners.get(name, set())
    apply_kept_fixtures(result, files, kept)
    apply_permanent_abi_exports(result, prepared, files)
    return result


def _prepare_sources(exports: set[str], sources: dict[str, str]) -> PreparedScan:
    used = member_uses(sources)
    defined = {
        definition[1]
        for source in sources.values()
        for definition in member_definitions(source)
    }
    instantiated = {
        member for source in sources.values() for member in INSTANTIATED.findall(source)
    }
    return PreparedScan(exports, sources, used, defined, instantiated)


def _prepare(files: dict[str, str]) -> PreparedScan:
    exports: set[str] = set()
    sources: dict[str, str] = {}
    for path, text in files.items():
        if path.startswith("rust/") and path.endswith(".rs"):
            exports.update(
                RUST_EXPORT.findall(without_comments(text, path, strings=True))
            )
        elif path.startswith("src/") and not path.startswith("src/tests/"):
            source = without_comments(text, path, strings=True)
            # extern "C" was masked with other strings; it isn't needed to find
            # names, but leaving its prefix would hide a one-line declaration.
            sources[path] = re.sub(r"\bextern\s+(?=\w)", "", source)
    return _prepare_sources(exports, sources)


def scan(
    files: dict[str, str], broad: bool = False, kept: tuple[KeptFixture, ...] = ()
) -> dict[str, set[str]]:
    """Each violation, with the uncalled members that hold its only references."""
    return _scan_prepared(_prepare(files), files, broad=broad, kept=kept)


def tracked_sources(*folders: str) -> dict[str, str]:
    """Tracked C++, Rust, `.ini` and Python sources under folders (default src/ and rust/)."""
    paths = subprocess.run(
        ["git", "ls-files", *(folders or ("src", "rust"))],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    return {
        path: (ROOT / path).read_text(errors="replace")
        for path in paths
        if Path(path).suffix
        in {".cpp", ".h", ".hpp", ".inc", ".mm", ".rs", ".ini", ".py"}
    }


def uncalled(files: dict[str, str]) -> dict[str, str]:
    """Exports held only by uncalled members, each with those members."""
    prepared = _prepare(files)
    enforced = set(_scan_prepared(prepared, files))
    return {
        row.split(" | ")[1]: ", ".join(sorted(members))
        for row, members in _scan_prepared(prepared, files, broad=True).items()
        if row not in enforced
    }


def report_uncalled() -> int:
    """List exports held only by uncalled members (#737 batch O) and free functions."""
    rows = uncalled(tracked_sources())
    for name, members in sorted(rows.items()):
        print(f"{name} | {members}")
    print(f"Exports held only by uncalled members: {len(rows)}")
    functions, test_only, exports = uncalled_free_functions(
        tracked_sources("src", "tools")
    )
    for name, where in sorted(functions.items()):
        print(f"uncalled free function | {name} | {where}")
    for name, where in sorted(test_only.items()):
        print(f"free function called only by tests or tools | {name} | {where}")
    for name, holders in sorted(exports.items()):
        print(f"{name} | {', '.join(sorted(holders))}")
    print(
        f"Uncalled free functions: {len(functions)}; called only by tests or tools: "
        f"{len(test_only)}; exports held only by uncalled free functions: "
        f"{len(exports)}"
    )
    return 0


def owners(text: str) -> dict[str, str]:
    """Baseline rows: export name to the owner that retires its evidence caller."""
    rows = {}
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            name, _, owner = line.partition(" | ")
            rows[name.strip()] = owner.strip()
    return rows


def uncalled_errors(found: dict[str, str], baseline: str, previous: str) -> list[str]:
    """The uncalled-member baseline only shrinks, and each row names its owner (#737 O).

    A row is an export held only by uncalled members; the owner issue that retires
    the fixture calling those members removes it.
    """
    rows, before = owners(baseline), owners(previous)
    errors = [
        f"new export held only by uncalled members: {name} ({found[name]})"
        for name in sorted(found.keys() - rows.keys())
    ]
    errors += [
        f"remove retired row: {name}" for name in sorted(rows.keys() - found.keys())
    ]
    errors += [
        f"uncalled baseline cannot grow: {name}"
        for name in sorted(rows.keys() - before.keys() - FIRST_SEEN)
    ]
    errors += [
        f"row names no owner issue: {name}"
        for name, owner in sorted(rows.items())
        if not re.search(r"#\d+", owner)
    ]
    return errors


def _git_blobs(revision: str, paths: Iterable[str]) -> dict[str, str]:
    """Read many blobs at revision with one `git cat-file --batch` call."""
    ordered = sorted(set(paths))
    if not ordered:
        return {}
    request = "".join(f"{revision}:{path}\n" for path in ordered).encode()
    raw = subprocess.check_output(
        ["git", "cat-file", "--batch"], cwd=ROOT, input=request
    )
    blobs: dict[str, str] = {}
    position = 0
    for path in ordered:
        newline = raw.index(b"\n", position)
        header = raw[position:newline].decode()
        position = newline + 1
        if header.endswith(" missing"):
            continue
        _, kind, size_text = header.rsplit(" ", 2)
        size = int(size_text)
        blob = raw[position : position + size]
        position += size + 1  # trailing newline
        if kind == "blob":
            blobs[path] = blob.decode()
    return blobs


def baselines(
    base_ref: str, relative: str, base_blobs: dict[str, str] | None = None
) -> tuple[str, str]:
    """A baseline's text in the tree and at base_ref; an absent base seeds once."""
    path = ROOT / relative
    baseline = path.read_text() if path.exists() else ""
    blobs = _git_blobs(base_ref, (relative,)) if base_blobs is None else base_blobs
    return baseline, blobs.get(relative, baseline)


def refused_uncalled(functions: dict[str, str]) -> dict[str, str]:
    """The uncalled free functions the gate refuses: all but the exempt kinds."""
    return {
        name: where
        for name, where in functions.items()
        if name not in ENTRY_POINTS and not ABI_CHECK.fullmatch(name)
    }


def check_uncalled_free(
    base_ref: str,
    functions: dict[str, str],
    base_blobs: dict[str, str] | None = None,
) -> list[str]:
    """Refuse an uncalled free function the baseline does not hold, and print it."""
    baseline, previous = baselines(base_ref, UNCALLED_FREE, base_blobs)
    errors = [
        error.replace(
            "export held only by uncalled members", "uncalled free function"
        ).replace("uncalled baseline", "uncalled-free-function baseline")
        for error in uncalled_errors(refused_uncalled(functions), baseline, previous)
    ]
    for error in errors:
        print(error)
    print(
        f"Uncalled free functions: {len(owners(baseline))} baselined; "
        f"{len(errors)} errors"
    )
    return errors


_SHARED_GATE: tuple[dict[str, str], tuple[KeptFixture, ...], set[str]] | None = None


def _stash_shared_gate(prepared: PreparedScan, files: dict[str, str]) -> None:
    global _SHARED_GATE
    if _SHARED_GATE is None:
        return
    _, kept, _ = _SHARED_GATE
    gate_suffixes = {".cpp", ".h", ".hpp", ".inc", ".rs"}
    gate_files = {
        path: text for path, text in files.items() if Path(path).suffix in gate_suffixes
    }
    fixtures = _extra_fixture_files(gate_files, kept)
    # Prepare member sets from the exact files the narrow gate scans: membership
    # in gate_files, plus any kept fixture loaded under src/ outside src/tests/.
    extra_src = any(
        path.startswith("src/") and not path.startswith("src/tests/")
        for path in fixtures
    )
    if extra_src:
        gate_prepared = _prepare({**gate_files, **fixtures})
    elif any(path not in gate_files for path in prepared.sources):
        narrow = {
            path: source
            for path, source in prepared.sources.items()
            if path in gate_files
        }
        gate_prepared = _prepare_sources(prepared.exports, narrow)
    else:
        gate_prepared = prepared
    hits = set(_scan_prepared(gate_prepared, {**gate_files, **fixtures}, kept=kept))
    _SHARED_GATE = (gate_files, kept, hits)


def check_uncalled(base_ref: str) -> int:
    files = tracked_sources()
    prepared = _prepare(files)
    enforced = set(_scan_prepared(prepared, files))
    rows = {
        row.split(" | ")[1]: ", ".join(sorted(members))
        for row, members in _scan_prepared(prepared, files, broad=True).items()
        if row not in enforced
    }
    _stash_shared_gate(prepared, files)
    base_blobs = _git_blobs(base_ref, (UNCALLED, UNCALLED_FUNCTIONS, UNCALLED_FREE))
    baseline, previous = baselines(base_ref, UNCALLED, base_blobs)
    errors = uncalled_errors(rows, baseline, previous)
    for error in errors:
        print(error)
    print(
        f"Exports held only by uncalled members: {len(owners(baseline))} baselined; {len(errors)} errors"
    )
    functions, previous = baselines(base_ref, UNCALLED_FUNCTIONS, base_blobs)
    uncalled_functions, _, held = uncalled_free_functions(
        tracked_sources("src", "tools")
    )
    found = {name: ", ".join(sorted(holders)) for name, holders in held.items()}
    function_errors = [
        error.replace("uncalled members", "uncalled free functions").replace(
            "uncalled baseline", "uncalled-function baseline"
        )
        for error in uncalled_errors(found, functions, previous)
    ]
    for error in function_errors:
        print(error)
    print(
        f"Exports held only by uncalled free functions: {len(owners(functions))} "
        f"baselined; {len(function_errors)} errors"
    )
    free_errors = check_uncalled_free(base_ref, uncalled_functions, base_blobs)
    return int(bool(errors or function_errors or free_errors))


def main() -> int:
    # Parsed in full before any check runs, so --help and a mistyped option
    # cost nothing. baseline_ratchet.main parses sys.argv again: it accepts the
    # same --base-ref, the only option left once --report-uncalled has returned.
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--base-ref",
        default="origin/rust-migration",
        help="the revision whose baselines may only shrink (default: %(default)s)",
    )
    parser.add_argument(
        "--report-uncalled",
        action="store_true",
        help="only list exports held by uncalled members, without the check",
    )
    args = parser.parse_args()
    if args.report_uncalled:
        return report_uncalled()
    global _SHARED_GATE
    import migration

    if ROOT == migration.ROOT:
        persist_masks(migration.COMMON_LOCAL / "growth-inputs")
    base = stacked_base.gate_base(args.base_ref, run=partial(vcs.git, cwd=ROOT))
    kept = kept_fixture_file()
    # baseline_ratchet.main reads src/ and rust/ for gate_violations; share that
    # exact prepared scan with check_uncalled when the file set and contents match.
    _SHARED_GATE = ({}, kept, set())
    try:
        uncalled_status = check_uncalled(base)
        shared = _SHARED_GATE

        def once(files: dict[str, str]) -> set[str]:
            if shared[0] and files == shared[0]:
                return shared[2]
            return gate_violations(files, kept=kept)

        return uncalled_status | baseline_ratchet.main(
            __doc__,
            ROOT,
            BASELINE,
            ("src", "rust"),
            {".cpp", ".h", ".hpp", ".inc", ".rs"},
            once,
            new_label="new orphan",
            summary="Orphan exports: {count} baselined violations",
        )
    finally:
        _SHARED_GATE = None


if __name__ == "__main__":
    raise SystemExit(main())
