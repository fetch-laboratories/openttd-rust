#!/usr/bin/env python3
"""Reject scalars that C++ and Rust pass in a register under different promises.

Rust may not return `bool` from a C entry or callback (#644). C++ may not declare
a parameter of one as a scoped enum narrower than 32 bits (#1666): GCC extends an
integer argument to 32 bits but no scoped enum, and Rust reads all 32.
"""

import argparse
import re
import runpy
from bisect import bisect_right
from pathlib import Path

from code_lines import persist_repo_masks, without_comments

ROOT = Path(__file__).resolve().parents[1]
IDENT = r"(?:r#)?[A-Za-z_]\w*"
PATH = rf"(?:::)?{IDENT}(?:\s*::\s*{IDENT})*"
TYPE = rf"(?:\(\s*)*{PATH}(?:\s*\))*"
C_FN = r'\bextern\s+(?:"C"\s+)?fn'
ENTRY = re.compile(rf"{C_FN}\s+\$?({IDENT})\s*(?:<[^{{;]*?>\s*)?\(")
ALIAS = re.compile(rf"\btype\s+({IDENT})\s*=\s*({TYPE})\s*;")
IMPORT = re.compile(rf"\buse\s+({PATH})\s+as\s+({IDENT})\s*;")
TRANSPARENT = re.compile(
    rf"#\[\s*repr\s*\(\s*transparent\s*\)\s*\]\s*(?:#\[[^]]*\]\s*)*"
    rf"(?:pub(?:\([^)]*\))?\s+)?struct\s+({IDENT})\s*[({{]\s*"
    rf"(?:pub(?:\([^)]*\))?\s+)?(?:{IDENT}\s*:\s*)?({TYPE})\s*,?\s*[)}}]"
)


def type_name(spelling: str) -> str:
    """Ignore path qualification and parentheses around a scalar type."""
    return re.findall(IDENT, spelling)[-1]


def closing(source: str, start: int, left: str, right: str) -> int:
    """Return the matching delimiter, including nested parameter types/blocks."""
    depth = 0
    for offset in range(start, len(source)):
        char = source[offset]
        depth += int(char == left) - int(char == right)
        if depth == 0:
            return offset
    raise ValueError(f"Unclosed {left} at {start}")


def test_ranges(source: str) -> list[tuple[int, int]]:
    """Rust-only service mocks never return to C++; keep their native service types."""
    ranges = []
    for match in re.finditer(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", source):
        start = source.find("{", match.end())
        semicolon = source.find(";", match.end())
        if start >= 0 and (semicolon < 0 or start < semicolon):
            ranges.append((match.start(), closing(source, start, "{", "}") + 1))
    return ranges


# The feature that only the tests of openttd-gui turn on, as `cargo fmt` writes it.
TEST_KIT = 'any(test, feature = "test-kit")'
TEST_MODULE = re.compile(
    r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*"
    rf"(?:pub(?:\([^)]*\))?\s+)?mod\s+({IDENT})\s*;"
)


def test_files(files: dict[str, str]) -> set[Path]:
    """Files of `#[cfg(test)] mod name;` declarations, which are test mocks too."""
    out = set()
    for path, source in files.items():
        parent = Path(path)
        directory = (
            parent.parent
            if parent.name in ("lib.rs", "main.rs", "mod.rs")
            else parent.with_suffix("")
        )
        for name in TEST_MODULE.findall(source):
            out |= {directory / f"{name}.rs", directory / name / "mod.rs"}
    return out


def file_violations(path: str, source: str, aliases: set[str]) -> list[str]:
    """One non-mock file's bool-returning C definitions and macro return types."""
    hits = []
    tests = test_ranges(source)
    for entry in ENTRY.finditer(source):
        if any(start <= entry.start() < end for start, end in tests):
            continue
        end = closing(source, entry.end() - 1, "(", ")")
        result = re.match(
            rf"\s*->\s*({TYPE})\s*(?:where\b[^{{;]*)?\{{", source[end + 1 :]
        )
        if result and type_name(result[1]) in aliases:
            line = source.count("\n", 0, entry.start()) + 1
            hits.append(
                f"{path}:{line}: extern C definition {entry[1]} returns {result[1]}"
            )
    # A return type supplied to a C-entry macro must be checked at its invocation.
    # This also covers `=> bool` entry lists used by the ground-vehicle facade.
    if re.search(rf"{C_FN}[^{{}};]*\$ret", source):
        for result in re.finditer(rf"(?:->|=>)\s*({TYPE})\s*(?:=>|[);])", source):
            if type_name(result[1]) in aliases and not any(
                start <= result.start() < end for start, end in tests
            ):
                line = source.count("\n", 0, result.start()) + 1
                hits.append(
                    f"{path}:{line}: C-entry macro supplies {result[1]} as return type"
                )
    return hits


def violations(files: dict[str, str]) -> list[str]:
    """Scan definitions, macro templates and visible simple type-alias chains."""
    sources = {
        path: without_comments(
            text.replace(TEST_KIT, "test".ljust(len(TEST_KIT))), path, strings=True
        )
        for path, text in files.items()
    }
    # Transparent single-field wrappers share their field's return ABI.
    aliases = {"bool"}
    bindings = [
        binding
        for source in sources.values()
        for pattern in (ALIAS, TRANSPARENT)
        for binding in pattern.findall(source)
    ] + [
        (name, target)
        for source in sources.values()
        for target, name in IMPORT.findall(source)
    ]
    while True:
        updated = aliases | {
            name for name, target in bindings if type_name(target) in aliases
        }
        if updated == aliases:
            break
        aliases = updated
    mocks = test_files(sources)
    return [
        hit
        for path, source in sources.items()
        if Path(path) not in mocks
        for hit in file_violations(path, source, aliases)
    ]


CPP_SUFFIXES = {".cc", ".cpp", ".h", ".hpp", ".inc", ".mm"}
CPP_MASKED = re.compile(
    r"//[^\n]*|/\*.*?\*/"
    r"|(?P<linkage>\bextern\s*\"C(?:\+\+)?\")"
    r"|\"(?:\\.|[^\"\\\n])*\"|'(?:\\.|[^'\\\n])'",
    re.S,
)
SCOPED_ENUM = re.compile(r"\benum\s+(?:class|struct)\s+(\w+)\s*:\s*([\w:\s]+?)\s*[{;]")
CPP_ALIAS = re.compile(
    r"\busing\s+(\w+)\s*=\s*([\w:]+)\s*;|\btypedef\s+([\w:]+)\s+(\w+)\s*;"
)
# A base type that is not here counts as narrow, so an unknown name is refused.
WIDE = {
    *("int", "unsigned", "unsigned int", "uint", "long", "unsigned long"),
    *("int32_t", "uint32_t", "int64_t", "uint64_t", "size_t"),
}
# Every function type that these files name or spell belongs to the boundary.
BOUNDARY_FILES = ("src/rust/", "generated-abi/")
LINKAGE = re.compile(r'\bextern\s*"C(\+\+)?"\s*')
CALLBACK = re.compile(r"\(\s*(OPENTTD_RUST_CALL\s*)?\*\s*\w*\s*\)\s*\(")
# `using F = R(A);`, `using F = R (*)(A);`, `typedef R F(A);` and `typedef R (*F)(A);`,
# each up to the parenthesis that opens its parameters.
FUNCTION_ALIAS = re.compile(
    r"\busing\s+(\w+)\s*=[^;=(){}]*(?:\([\w\s]*\*\s*\)\s*)?\("
    r"|\btypedef\b[^;=(){}]*?\(\s*(?:\w+\s+)?\*\s*(\w+)\s*\)\s*\("
    r"|\btypedef\b[^;=(){}]*?\b(\w+)\s*\("
)
FUNCTION_REALIAS = re.compile(
    r"\busing\s+(\w+)\s*=\s*([\w:]+)\s*\*?\s*;"
    r"|\btypedef\s+([\w:]+)\s*\*?\s*(\w+)\s*;"
)
# The linker's `--wrap` of a C++ function by its mangled name: C++ on both sides.
WRAPPED = re.compile(r"\b__(?:real|wrap)__Z\w+\s*\(")


def blank(text: str) -> str:
    """Spaces in place of the text, on the same lines."""
    return re.sub(r"[^\n]", " ", text)


def cpp_code(text: str) -> str:
    """C++ without comments and literals, retaining positions and linkage."""
    return CPP_MASKED.sub(lambda m: m[0] if m["linkage"] else blank(m[0]), text)


def narrow_scoped_enums(sources: dict[str, str]) -> set[str]:
    """Names of the scoped enums narrower than 32 bits, and of their aliases."""
    names = {
        name
        for source in sources.values()
        for name, base in SCOPED_ENUM.findall(source)
        if " ".join(base.split()).removeprefix("std::") not in WIDE
    }
    aliases = [
        (name or old_name, (target or old_target).split("::")[-1])
        for source in sources.values()
        for name, target, old_target, old_name in CPP_ALIAS.findall(source)
    ]
    while added := {name for name, target in aliases if target in names} - names:
        names |= added
    return names


def linkage_end(source: str, start: int) -> int:
    """End of the block, definition or declaration that a linkage begins."""
    body = re.compile(r"[{;]").search(source, start)
    if body is None:
        return len(source)
    if body[0] == ";":
        return body.end()
    return closing(source, body.start(), "{", "}") + 1


def boundary_spans(path: str, source: str) -> list[tuple[int, int]]:
    """What has C linkage, and the parameters of pointers to Rust or C++ callbacks."""
    spans = []
    for match in LINKAGE.finditer(source):
        if match[1] is None:
            spans.append((match.end(), linkage_end(source, match.end())))
    for match in CALLBACK.finditer(source):
        if match[1] or path.startswith(BOUNDARY_FILES):
            start = match.end() - 1
            spans.append((start, closing(source, start, "(", ")") + 1))
    return spans


def aliased_spans(sources: dict[str, str]) -> dict[str, list[tuple[int, int]]]:
    """The parameters of the named function types that the boundary uses."""
    aliases = [
        (match[1] or match[2] or match[3], path, match.end() - 1)
        for path, source in sources.items()
        for match in FUNCTION_ALIAS.finditer(source)
    ]
    renamed = [
        (name or old_name, (target or old_target).split("::")[-1])
        for source in sources.values()
        for name, target, old_target, old_name in FUNCTION_REALIAS.findall(source)
    ]
    used = {
        word
        for path, source in sources.items()
        for start, end in (
            [(0, len(source))]
            if path.startswith(BOUNDARY_FILES)
            else boundary_spans(path, source)
        )
        for word in re.findall(r"\w+", source[start:end])
    }
    while added := {target for name, target in renamed if name in used} - used:
        used |= added
    spans: dict[str, list[tuple[int, int]]] = {}
    for name, path, start in aliases:
        if name in used:
            end = closing(sources[path], start, "(", ")") + 1
            spans.setdefault(path, []).append((start, end))
    return spans


def without_cpp_functions(source: str) -> str:
    """Blank the C++ functions that stand between C ones."""
    for match in reversed(list(LINKAGE.finditer(source))):
        if match[1]:
            end = linkage_end(source, match.end())
            source = (
                source[: match.start()]
                + blank(source[match.start() : end])
                + source[end:]
            )
    for match in WRAPPED.finditer(source):
        end = closing(source, match.end() - 1, "(", ")") + 1
        source = (
            source[: match.start()] + blank(source[match.start() : end]) + source[end:]
        )
    return source


def scoped_enum_parameters(files: dict[str, str]) -> list[str]:
    """Scan C++ declarations, definitions and callback types at the boundary."""
    sources = {path: cpp_code(text) for path, text in files.items()}
    names = narrow_scoped_enums(sources)
    if not names:
        return []
    parameter = re.compile(
        r"(?<=[(,])(?<!\bsizeof\()(?<!\balignof\()\s*(?:\[\[[^]]*\]\]\s*)?(?:const\s+)?(?:enum\s+)?(?:::\s*)?"
        rf"(?:\w+\s*::\s*)*({'|'.join(sorted(names))})\b"
        r"(?:\s+const\b)?(?:\s+\w+)?\s*(?:=[^,()]*)?(?=[,)])"
    )
    sources = {path: without_cpp_functions(text) for path, text in sources.items()}
    aliased = aliased_spans(sources)
    hits = []
    for path, source in sources.items():
        found = {
            match.start(1): match[1]
            for start, end in boundary_spans(path, source) + aliased.get(path, [])
            for match in parameter.finditer(source, start, end)
        }
        lines = [match.start() for match in re.finditer(r"\n", source)]
        hits += [
            f"{path}:{bisect_right(lines, at) + 1}: C parameter of scoped enum {name};"
            " declare its base integer and convert at the call"
            for at, name in sorted(found.items())
        ]
    return hits


def cpp_sources() -> dict[str, str]:
    """The game's and the fixtures' C++, and the tables generated from Rust."""
    generator = runpy.run_path(str(ROOT / "tools/generate-abi.py"))
    sources = {
        str(path.relative_to(ROOT)): path.read_text(errors="replace")
        for directory in ("src", "tools")
        for path in sorted((ROOT / directory).rglob("*"))
        if path.suffix in CPP_SUFFIXES and "3rdparty" not in path.parts
    }
    generated = generator["generate"](ROOT)
    return sources | {f"generated-abi/{name}": generated[name] for name in generated}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="*", type=Path, help="Rust files only")
    args = parser.parse_args()
    persist_repo_masks(ROOT)
    paths = args.files or sorted(
        path
        for src in sorted((ROOT / "rust").glob("*/src"))
        if src.is_dir()
        for path in src.rglob("*.rs")
    )
    hits = violations({str(path): path.read_text() for path in paths})
    for hit in hits:
        print(hit)
    print(f"Rust C bool returns: {len(hits)} violations")
    enums = [] if args.files else scoped_enum_parameters(cpp_sources())
    for hit in enums:
        print(hit)
    print(f"C++ scoped enum parameters: {len(enums)} violations")
    return int(bool(hits or enums))


if __name__ == "__main__":
    raise SystemExit(main())
