#!/usr/bin/env python3
"""Reject a core header that reaches a header of tables C++ fills for Rust (#1074).

A table of C++ functions or addresses that Rust reads lives in a `src/rust/*_table.h`
header, in a generated `abi-table-*.h` header, or in a generated record header named in
TABLE_RECORDS, that only the C++ that
fills or calls it includes. A core header is any header under `src/` outside
`src/rust/` and `src/tests/`. Every project-local include, quoted or angled, is followed
as the compiler resolves it: a quoted name first against the including file's directory,
then each name against SEARCH_PATH. Names that resolve nowhere (system headers, other
generated headers) are not followed. The check needs no build.

It also refuses a service table, a `struct OpenTTD...Services` or `OpenTTD...Leaves`
in a header under `src/rust/`, whose members a change leaves out of name order (#1145).
A blank or comment-only line ends a group; members sort within a group. Against the
merge base with --base-ref, a table is refused when it is new and unsorted, when an
out-of-order pair has a member that is new to it or that moved past the other, when a
line newly holds two members, or when it is unsorted and laid out in a Rust file under
`rust/openttd-kernels/src/` that the merge base lacks (#1221).

Against the same merge base it refuses a service table that grows in a header a core
header reaches, unless that header is a table header (#1183): a table new to its header
(one moved there unchanged counts) or one that holds a member name its base lacks, a
renamed member included. For this check tables are read in every header under `src/`,
so a table declared in a core header is reached by that header itself. Removing members
passes, and so does a table header's growth.

Last, it refuses a system header that a source under `src/` first includes after
`safeguards.h`, directly or through project headers, and did not at the merge base:
`safeguards.h` poisons names the standard headers use, which MSVC refuses where GCC and
Clang do not, so only the queue's Windows build saw it (#1420, #1449). An include cut
from above `safeguards.h` moves a header below it as much as one added there. Conditions
around includes are not read.
"""

import argparse
import functools
import os
import re
import subprocess
from collections import deque
from collections.abc import Callable, Iterable, Iterator, Mapping
from itertools import pairwise
from pathlib import Path, PurePosixPath

import stacked_base
import vcs

ROOT = Path(__file__).resolve().parents[1]
GENERATED = PurePosixPath("generated-abi")
# The build's include path for game objects: `src/` and, from cmake/Rust.cmake, the
# generated ABI directory and `src/rust/`.
SEARCH_PATH = (PurePosixPath("src"), PurePosixPath("src/rust"), GENERATED)
TABLE_RECORDS = frozenset({"abi-record-setting_addresses.h"})
INCLUDE = re.compile(r'^[ \t]*#[ \t]*include[ \t]*([<"])([^>"\n]+)[>"]', re.M)
HEADER_SUFFIXES = (".h", ".hpp")
SAFEGUARDS = PurePosixPath("src/safeguards.h")
SERVICE_TABLE = re.compile(
    r"^(?:typedef )?(?:template <[^>\n]*> )?struct (OpenTTD\w*(?:Services|Leaves)) \{\n"
    r"(.*?)^\}[^;\n]*;",
    re.M | re.S,
)
# The same where a declaration may be indented, as inside a namespace: what the
# placement check reads, which a table nested anywhere must not escape.
# Its body ends at the brace that matches its own, past nested declarations.
INDENTED_TABLE = re.compile(
    r"^[ \t]*(?:typedef\s+)?(?:template\s*<[^>\n]*>\s*)?struct\s+"
    r"(OpenTTD\w*(?:Services|Leaves))\s*\{",
    re.M,
)
# A function pointer member's name, past a calling-convention macro.
POINTER_NAME = re.compile(r"\(\s*(?:\w+\s+)?\*\s*(\w+)\s*\)")
# A comment, which becomes its own line breaks so that line numbers survive.
COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)
LAYOUT = re.compile(r'"(OpenTTD\w*(?:Services|Leaves))"\s*\[')
CRATE = "rust/openttd-kernels/src"
# A table's groups, each a list of its lines' member names.
Groups = list[list[tuple[str, ...]]]
# Translation phases 2 and 3: a comment becomes one space. Header names after `#include`,
# raw strings and other literals are kept whole, so "//" or "/*" inside one is not taken
# for a comment.
LEXEME = re.compile(
    r"^[ \t]*#[ \t]*include[ \t]*<[^>\n]*>"
    r"|//[^\n]*|/\*.*?\*/"
    r'|\b(?:u8|u|U|L)?R"(?P<delimiter>[^()\\\s]{0,16})\(.*?\)(?P=delimiter)"'
    r'|"(?:\\.|[^"\\\n])*"'
    r"|'(?:\\.|[^'\\\n])*'",
    re.S | re.M,
)


def directives(text: str) -> str:
    """The text as the preprocessor reads directives: splices joined, comments spaces."""
    joined = text.replace("\\\n", "")
    return LEXEME.sub(lexeme, joined)


def lexeme(match: re.Match[str]) -> str:
    """A comment becomes a space and a raw string an empty one; anything else stays."""
    if match.group(0)[0] == "/":
        return " "
    return '""' if match.group("delimiter") is not None else match.group(0)


def normal(path: PurePosixPath) -> PurePosixPath:
    """Fold `..` and `.` parts, as the file system does for an existing directory."""
    parts: list[str] = []
    for part in path.parts:
        if part == "..":
            if parts:
                parts.pop()
        elif part != ".":
            parts.append(part)
    return PurePosixPath(*parts)


def is_table(path: PurePosixPath) -> bool:
    if path.parent == GENERATED:
        return path.name in TABLE_RECORDS or (
            path.name.startswith("abi-table-") and path.suffix in HEADER_SUFFIXES
        )
    return path.parent == PurePosixPath("src/rust") and path.name.endswith("_table.h")


def is_core(path: PurePosixPath) -> bool:
    return (
        path.suffix in HEADER_SUFFIXES
        and path.parts[:1] == ("src",)
        and path.parts[:2] not in (("src", "rust"), ("src", "tests"))
    )


def resolve(
    files: Mapping[PurePosixPath, str], includer: PurePosixPath, form: str, name: str
) -> PurePosixPath | None:
    directories = ((includer.parent,) if form == '"' else ()) + SEARCH_PATH
    for directory in directories:
        candidate = normal(directory / name)
        if candidate in files or is_table(candidate):
            return candidate
    return None


@functools.cache  # The late-include check reads two trees that share most files.
def include_lines(text: str) -> list[tuple[str, str]]:
    """The form, `<` or `"`, and name of each `#include`, in order."""
    return [(form, name.strip()) for form, name in INCLUDE.findall(directives(text))]


def includes(
    files: Mapping[PurePosixPath, str], path: PurePosixPath
) -> list[PurePosixPath]:
    found = []
    for form, name in include_lines(files.get(path, "")):
        target = resolve(files, path, form, name)
        if target is not None:
            found.append(target)
    return found


def violations(
    files: Mapping[PurePosixPath, str],
    goal: Callable[[PurePosixPath], bool] = is_table,
) -> list[str]:
    """One line per core header that reaches a goal (a table header), with its
    first chain."""
    hits = []
    edges: dict[PurePosixPath, list[PurePosixPath]] = {}
    for root in sorted(filter(is_core, files)):
        chain = {root: root}
        queue = deque([root])
        while queue:
            current = queue.popleft()
            if goal(current):
                steps = [current]
                while steps[-1] != root:
                    steps.append(chain[steps[-1]])
                hits.append(" -> ".join(str(step) for step in reversed(steps)))
                break
            if current not in edges:
                edges[current] = includes(files, current)
            for target in edges[current]:
                if target not in chain:
                    chain[target] = current
                    queue.append(target)
    return hits


class Reach:
    """What the includes of a tree's files reach, read in the order written."""

    def __init__(self, files: Mapping[PurePosixPath, str]) -> None:
        self.files = files
        self.edges: dict[PurePosixPath, list[PurePosixPath | str]] = {}

    def included(self, path: PurePosixPath) -> list[PurePosixPath | str]:
        """What a file includes: a project file, or a system header by name. An
        angled name that no project file has is one, save a generated `abi-` one."""
        if path not in self.edges:
            self.edges[path] = [
                target or name
                for form, name in include_lines(self.files.get(path, ""))
                if (target := resolve(self.files, path, form, name))
                or (form == "<" and not name.startswith("abi-"))
            ]
        return self.edges[path]

    def system(
        self, items: Iterable[PurePosixPath | str], visited: set[PurePosixPath]
    ) -> set[str]:
        """The system headers the items reach through files not yet visited."""
        found = set[str]()
        for item in items:
            if isinstance(item, str):
                found.add(item)
            elif item not in visited:
                visited.add(item)
                found |= self.system(self.included(item), visited)
        return found


def late_includes(files: Mapping[PurePosixPath, str]) -> dict[PurePosixPath, set[str]]:
    """The system headers each source first reaches after `safeguards.h`."""
    reach = Reach(files)
    found: dict[PurePosixPath, set[str]] = {}
    for source, text in files.items():
        if source.suffix != ".cpp" or SAFEGUARDS.name not in text:
            continue
        items = reach.included(source)
        if SAFEGUARDS not in items:
            continue
        cut, visited = items.index(SAFEGUARDS), {source}
        early = reach.system(items[:cut], visited)
        if late := reach.system(items[cut:], visited) - early:
            found[source] = late
    return found


def late_include_hits(
    head: Mapping[PurePosixPath, str], base: Mapping[PurePosixPath, str]
) -> list[str]:
    """One line per source that lets a system header in after `safeguards.h` that it
    did not at the base."""
    before = late_includes(base)
    return [
        f"{source}: {', '.join(sorted(new))}"
        for source, late in sorted(late_includes(head).items())
        if (new := late - before.get(source, set()))
    ]


def declarators(statement: str) -> list[str]:
    """A declaration split at its top-level commas. Template brackets count only
    outside parentheses and brackets, and `<<` is a shift, never one."""
    parts, depth, angles, start = [], 0, 0, 0
    for index, character in enumerate(statement):
        if character in "([{":
            depth += 1
        elif character in ")]}":
            depth -= 1
        elif (
            depth == 0
            and character == "<"
            and "<<" not in statement[max(0, index - 1) : index + 2]
        ):
            angles += 1
        elif depth == 0 and character == ">":
            angles = max(0, angles - 1)
        elif character == "," and depth == angles == 0:
            parts.append(statement[start:index])
            start = index + 1
    return [*parts, statement[start:]]


def members(line: str) -> tuple[str, ...]:
    """The names a member line declares, comments removed; none for a blank line."""
    code = COMMENT.sub("", line)
    names = []
    for statement in filter(None, (part.strip() for part in code.split(";"))):
        for declarator in declarators(statement):
            pointer = POINTER_NAME.search(declarator)
            if pointer:
                names.append(pointer.group(1))
                continue
            declarator = re.sub(r"\[.*|=.*", "", declarator)
            names += re.findall(r"\w+", declarator)[-1:]
    return tuple(names)


def service_tables(
    files: Mapping[PurePosixPath, str],
) -> dict[str, tuple[PurePosixPath, Groups]]:
    """Each service table in a header under `src/rust/` by name: its header and its
    members in groups."""
    return {
        name: (path, groups)
        for name, path, groups in declared_tables(files)
        if path.parts[:2] == ("src", "rust")
    }


def table_bodies(text: str, nested: bool) -> Iterator[tuple[str, str]]:
    """Each service table's name and body in a header's comment-free text: as
    the sort check has always read them, or, `nested`, indented and to the
    brace matching the table's own."""
    if not nested:
        for match in SERVICE_TABLE.finditer(text):
            yield match.group(1), match.group(2)
        return
    for match in INDENTED_TABLE.finditer(text):
        depth, end = 1, match.end()
        while depth and end < len(text):
            depth += {"{": 1, "}": -1}.get(text[end], 0)
            end += 1
        yield match.group(1), text[match.end() : end - 1]


def declared_tables(
    files: Mapping[PurePosixPath, str], nested: bool = False
) -> Iterator[tuple[str, PurePosixPath, Groups]]:
    """Each service table in any header: its name, header and members in groups."""
    for path in sorted(files):
        if path.suffix not in HEADER_SUFFIXES:
            continue
        text = COMMENT.sub(lambda c: "\n" * c.group(0).count("\n"), files[path])
        for name, body in table_bodies(text, nested):
            groups: Groups = [[]]
            for line in body.split("\n"):
                names = members(line)
                if names:
                    groups[-1].append(names)
                elif groups[-1]:
                    groups.append([])
            yield name, path, [group for group in groups if group]


def grown(
    head: Mapping[PurePosixPath, str], base: Mapping[PurePosixPath, str]
) -> dict[PurePosixPath, list[str]]:
    """Each header holding a table new to it or with a member name its base lacks,
    with one line per such table."""

    def names(
        files: Mapping[PurePosixPath, str],
    ) -> dict[tuple[str, PurePosixPath], set[str]]:
        return {
            (name, path): {n for group in groups for line in group for n in line}
            for name, path, groups in declared_tables(files, nested=True)
        }

    before = names(base)
    found: dict[PurePosixPath, list[str]] = {}
    for (name, path), members_now in sorted(names(head).items()):
        if (name, path) not in before:
            found.setdefault(path, []).append(f"{name} is new to this header")
        elif added := sorted(members_now - before[name, path]):
            found.setdefault(path, []).append(f"{name} gains {', '.join(added)}")
    return found


def growth_hits(
    head: Mapping[PurePosixPath, str], base: Mapping[PurePosixPath, str]
) -> list[str]:
    """One line per table grown in a header that a core header reaches, not a
    table header, with the first include chain."""
    hits = []
    for header, tables in grown(head, base).items():
        if is_table(header):
            continue
        chains = violations(head, lambda path, header=header: path == header)
        if chains:
            hits += [f"{header}: {table} (reached by {chains[0]})" for table in tables]
    return hits


def out_of_order(groups: Groups) -> list[tuple[str, str]]:
    """Adjacent members of one group whose second sorts before its first."""
    pairs = []
    for group in groups:
        names = [name for line in group for name in line]
        pairs += [(a, b) for a, b in pairwise(names) if b < a]
    return pairs


def shared_lines(groups: Groups) -> list[tuple[str, ...]]:
    return [line for group in groups for line in group if len(line) > 1]


def table_faults(groups: Groups, base: Groups | None, absolute: bool) -> list[str]:
    """The pairs and lines that leave a table less sorted than its base."""
    pairs, lines = out_of_order(groups), shared_lines(groups)
    if base is not None and not absolute:
        order = {
            name: index
            for index, name in enumerate(n for g in base for line in g for n in line)
        }
        pairs = [
            (a, b)
            for a, b in pairs
            if a not in order or b not in order or order[a] > order[b]
        ]
        together = [set(line) for line in shared_lines(base)]
        lines = [
            line for line in lines if not any(set(line) <= old for old in together)
        ]
    return [f"{b} sorts before {a}" for a, b in pairs] + [
        f"one line holds {', '.join(line)}" for line in lines
    ]


def laid_out(rust: Iterable[str]) -> set[str]:
    """The service tables a Rust file's `layouts!` entries name."""
    return {name for text in rust for name in LAYOUT.findall(text)}


def unsorted(
    head: Mapping[PurePosixPath, str],
    base: Mapping[PurePosixPath, str],
    added: Mapping[PurePosixPath, str],
) -> list[str]:
    """One line per service table the change leaves less sorted than its base.

    head and base map headers to their text; added maps each Rust file the
    change adds under CRATE to its text at the head."""
    before = {name: groups for name, (_, groups) in service_tables(base).items()}
    new = {name: path for path, text in added.items() for name in laid_out([text])}
    hits = []
    for name, (header, groups) in service_tables(head).items():
        absolute = name not in before or name in new
        for fault in table_faults(groups, before.get(name), absolute):
            reason = (
                f"laid out in {new[name]}, which this change adds"
                if name in new
                else "new table"
                if name not in before
                else "new or moved member"
            )
            hits.append(f"{header}: {name}: {fault} ({reason})")
    return hits


def tree(
    root: Path, suffixes: tuple[str, ...] = (*HEADER_SUFFIXES, ".inc")
) -> dict[PurePosixPath, str]:
    return {
        PurePosixPath(path.relative_to(root).as_posix()): path.read_text(
            errors="replace"
        )
        for path in (root / "src").rglob("*")
        if path.suffix in suffixes and path.is_file()
    }


def git(root: Path, *arguments: str) -> str:
    return vcs.git(*arguments, cwd=root, errors="replace")


def revision_headers(
    root: Path,
    revision: str,
    directory: str = "src/rust",
    suffixes: tuple[str, ...] = HEADER_SUFFIXES,
) -> dict[PurePosixPath, str]:
    """The files under a directory with one of the suffixes, by default headers, at a
    revision, read in one Git call."""
    names = [
        name
        for name in git(
            root, "ls-tree", "-r", "--name-only", revision, directory
        ).splitlines()
        if name.endswith(suffixes)
    ]
    texts = vcs.blobs(revision, names, cwd=root, errors="replace")
    return {PurePosixPath(name): text for name, text in texts.items()}


def merge_base(root: Path, base_ref: str, announce: bool = True) -> str:
    run = functools.partial(git, root)
    return stacked_base.gate_base(base_ref, run=run, announce=announce)


def table_growth_hits(root: Path, base_ref: str) -> list[str]:
    """The growth check against the merge base of base_ref and HEAD, which
    sort_hits announces."""
    base = merge_base(root, base_ref, announce=False)
    return growth_hits(tree(root), revision_headers(root, base, "src"))


def late_hits(root: Path, base_ref: str) -> list[str]:
    """The late-include check against the merge base of base_ref and HEAD, which
    sort_hits announces."""
    base = merge_base(root, base_ref, announce=False)
    suffixes = (*HEADER_SUFFIXES, ".inc", ".cpp")
    return late_include_hits(
        tree(root, suffixes), revision_headers(root, base, "src", suffixes)
    )


def sort_hits(root: Path, base_ref: str) -> list[str]:
    """The sort check against the merge base of base_ref and HEAD."""
    base = merge_base(root, base_ref)
    # NUL-delimited bytes, so Git quotes no path and no newline is translated;
    # decoded as the file system decodes the names on disk (review of #1229).
    listed = subprocess.run(
        ["git", "ls-tree", "-r", "-z", "--name-only", base, "rust"],
        cwd=root,
        capture_output=True,
        check=True,
    ).stdout
    known = {os.fsdecode(name) for name in listed.split(b"\0")}
    added = {
        name: path.read_text(errors="replace")
        for src in sorted((root / "rust").glob("*/src"))
        if src.is_dir()
        for path in sorted(src.rglob("*.rs"))
        if path.is_file()
        and str(name := PurePosixPath(path.relative_to(root).as_posix())) not in known
    }
    return unsorted(tree(root), revision_headers(root, base), added)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument(
        "--base-ref",
        default="origin/rust-migration",
        help="compare service tables' order with the merge base of this and HEAD",
    )
    args = parser.parse_args()
    hits = violations(tree(args.root))
    for hit in hits:
        print(f"core header reaches a table header: {hit}")
    print(f"Table headers reached from core headers: {len(hits)}")
    order = sort_hits(args.root, args.base_ref)
    for hit in order:
        print(f"service table left unsorted: {hit}")
    print(f"Service tables left less sorted: {len(order)}")
    growth = table_growth_hits(args.root, args.base_ref)
    for hit in growth:
        print(f"service table grown in a header core headers reach: {hit}")
    if growth:
        print(
            "Move each such table to a `src/rust/*_table.h` header that only the C++ "
            "that fills or calls it includes, and leave a forward declaration in the "
            "wide header (docs/porting.md#code-standards)."
        )
    print(f"Service tables grown where core headers reach: {len(growth)}")
    late = late_hits(args.root, args.base_ref)
    for hit in late:
        print(f"system header first included after safeguards.h: {hit}")
    if late:
        print("Include each header that brings one in before safeguards.h.")
    print(f"Sources with a new system header after safeguards.h: {len(late)}")
    return int(bool(hits or order or growth or late))


if __name__ == "__main__":
    raise SystemExit(main())
