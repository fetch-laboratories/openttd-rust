#!/usr/bin/env python3
"""Generate native ABI probes, typed service visitors and shared record declarations.

Fragments are rebuildable build outputs; Rust is the only field inventory.
"""

import argparse
import re
from collections import defaultdict
from collections.abc import Iterator
from itertools import pairwise
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
DECLARATION = re.compile(
    r'"([^"]+)"\s*\["([^"]+)"\]\s*=>\s*([^{}]+)\{([^{}]*)\}'
    r"\s*(?:width\s+(\w+)\s*:\s*([^;]+))?;"
)
RECORDS = re.compile(r"shared_records!\s*\{\s*fn\s+\w+\s*;(.*?)\n\}", re.S)
RECORD = re.compile(
    r'"([^"]+)"\s*\["([^"]+)"\]\s*=>\s*pub\s+(struct|union)\s+(\w+)\s*'
    r"(?:<\s*(\w+)\s*=\s*([^<>{}]+?)\s*>\s*)?\{([^{}]*)\}"
)
SERVICE_TABLE_HEADER = re.compile(
    r'"([^"]+)"\s*\[\s*"([^"]+)"\s*\]\s*=>\s*pub\s+struct\s+(\w+)\s*\{'
)
HEADER_STRUCT = re.compile(
    r"(?:typedef\s+)?struct\s*(?:alignas\s*\([^)]*\)\s*)*(\w+)?\s*\{([^{}]*)\}\s*(\w+)?\s*;",
    re.S,
)
CALLBACK = re.compile(
    r'(?:unsafe\s+)?extern\s+"C"\s+fn\s*\((.*?)\)(?:\s*->\s*(.+))?', re.S
)
OPTION = re.compile(r"(?:(?:std|core)::option::)?Option\s*<\s*(.+)\s*>", re.S)
PARAM_NAME = re.compile(r"^(?:r#)?[A-Za-z_][A-Za-z0-9_]*\s*:(?!:)\s*")
STATIC_REF = re.compile(r"&'static\s+(mut\s+)?(.+)", re.S)
NATIVE_TYPE_DEF = re.compile(
    r"(?:^|\n)\s*(class|struct)\s+(?:alignas\s*\([^)]*\)\s+)?([A-Za-z_]\w*)"
    r"\s*(?:final\s*)?(?::[^{;]+)?\{"
)
NATIVE_TYPE_FWD = re.compile(r"(?:^|\n)\s*(class|struct)\s+([A-Za-z_]\w*)\s*;")
PRIMITIVES = {
    "bool": "bool",
    "c_void": "void",
    "usize": "std::size_t",
    "isize": "std::ptrdiff_t",
    "u8": "uint8_t",
    "u16": "uint16_t",
    "u32": "uint32_t",
    "u64": "uint64_t",
    "i8": "int8_t",
    "i16": "int16_t",
    "i32": "int32_t",
    "i64": "int64_t",
}
TRANSPARENT = re.compile(
    r"#\[repr\(transparent\)\][^;{]*?\bstruct\s+(\w+)\s*\("
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?([\w:]+)\s*\)\s*;"
)
ALIAS = re.compile(r"\btype\s+(\w+)\s*=\s*([\w:]+)\s*;")
USE = re.compile(r"^\s*(?:pub(?:\s*\([^)]*\))?\s+)?use\s+([^;]+);", re.M)
DECLARED_PREFIX = re.compile(
    r"\bdeclared_prefix!\s*[({]\s*(\w+)\s*\{\s*\w+\s*:\s*(\w+)\s*,?\s*\}\s*[)}]"
)
OPAQUE = re.compile(r"pub\s+struct\s+(\w+)\s*\{\s*_private:\s*\[u8;\s*0\],?\s*\}")


class Field(NamedTuple):
    name: str
    cpp_type: str
    pointee_tag: str | None
    dimensions: str = ""


def split_fields(body: str) -> list[str]:
    """Split a field list at top-level commas, outside brackets and native type strings."""
    fields, depth, quoted, start = [], 0, False, 0
    for index, char in enumerate(body):
        if char == '"':
            quoted = not quoted
        elif not quoted and char in "<[(":
            depth += 1
        elif (
            not quoted
            and char in ">])"
            and body[index - 1 : index + 1] not in ("=>", "->")
        ):
            depth -= 1
        elif not quoted and depth == 0 and char == ",":
            fields.append(body[start:index])
            start = index + 1
    return [field for field in fields + [body[start:]] if field.strip()]


class TypeInfo(NamedTuple):
    cpp: str
    kind: str
    header: str
    tag: str = "struct"


class TableField(NamedTuple):
    name: str
    cpp_type: str
    is_callback: bool
    callback_sig: tuple[str, str] | None = None
    is_optional: bool = False


class ServiceTable(NamedTuple):
    cpp: str
    group: str
    rust: str
    fields: list[TableField]
    includes: tuple[str, ...] = ()
    forward_decls: tuple[tuple[str, str], ...] = ()


class _AbiIndex(NamedTuple):
    scalars: "Scalars"
    headers: dict[str, tuple[str, str]]
    declared: list["Declaration"]
    shared_raw: list[tuple[str, str, str, str, str, str]]
    table_raw: list[tuple[str, str, str, str, str, str]]
    type_map: dict[tuple[str, str], TypeInfo]
    ambiguous: set[tuple[str, str]]
    opaque_names: set[str]
    opaque_defs: dict[tuple[str, str], str]
    native_tags: dict[str, str]


class SharedRecord(NamedTuple):
    cpp: str
    group: str
    rust: str
    fields: list[Field]
    kind: str = "struct"


class AbiField(NamedTuple):
    rust: str
    cpp: str


class Declaration(NamedTuple):
    cpp: str
    group: str
    rust: str
    fields: list[AbiField]
    width: str
    width_type: str


def crate_src_dirs(root: Path) -> list[tuple[str, Path]]:
    """(crate module prefix, src directory) for each Rust workspace crate."""
    rust = root / "rust"
    if not rust.is_dir():
        return []
    result: list[tuple[str, Path]] = []
    for src in sorted(rust.glob("*/src")):
        if not src.is_dir():
            continue
        crate = src.parent.name
        prefix = "" if crate == "openttd-kernels" else crate.replace("-", "_")
        result.append((prefix, src))
    return result


def rust_source_paths(root: Path) -> list[Path]:
    """Every Rust source file across workspace crates, in path order."""
    return [
        path for _, src in crate_src_dirs(root) for path in sorted(src.rglob("*.rs"))
    ]


def rust_sources(root: Path) -> list[tuple[Path, str]]:
    """Comment-stripped Rust sources across every workspace crate, in path order."""
    return [
        (path, strip_comments(path.read_text(encoding="utf-8")))
        for path in rust_source_paths(root)
    ]


def module_path(source: Path, root: Path) -> str:
    """The module a Rust source defines: `openttd-kernels` stays unprefixed, other crates
    prefix with `<crate_ident>::`."""
    rel = source.relative_to(root / "rust")
    crate = rel.parts[0]
    src = root / "rust" / crate / "src"
    parts = list(source.relative_to(src).with_suffix("").parts)
    if parts[-1] in ("lib", "mod"):
        parts.pop()
    if crate != "openttd-kernels":
        parts.insert(0, crate.replace("-", "_"))
    return "::".join(parts)


def use_tree(prefix: str, tree: str) -> Iterator[tuple[str, str]]:
    """(local name, full path) of each name a `use` tree imports, groups and renames included."""
    tree = tree.strip()
    brace = tree.find("{")
    if brace < 0:
        path, _, local = tree.partition(" as ")
        path = f"{prefix}{path.strip()}"
        name = path.rsplit("::", 1)[-1]
        if name == "self":
            path = path.rsplit("::", 1)[0]
            name = path.rsplit("::", 1)[-1]
        if name != "*":
            yield (local.strip() or name, path)
        return
    head = prefix + tree[:brace].strip()
    for item in split_fields(
        tree[brace + 1 : tree.rindex("}")].replace("{", "(").replace("}", ")")
    ):
        yield from use_tree(head, item.replace("(", "{").replace(")", "}"))


INLINE_MOD = re.compile(r"\bmod\s+(\w+)\s*\{")
# A comment or literal, whose braces, `mod` and `use` are not code: a line comment, the
# start of a block comment (literal_spans finds its balanced end, since Rust nests them),
# a raw string, a (byte) string or a char literal (not a lifetime).
LITERAL = re.compile(
    r"//[^\n]*|/\*|\bb?r(#*)\".*?\"\1|\bb?\"(?:[^\"\\]|\\.)*\"|\"(?:[^\"\\]|\\.)*\""
    r"|\bb?'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'"
    r"|'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'",
    re.S,
)


def block_comment_end(text: str, start: int) -> int:
    """The end of the block comment opening at `start`, nested ones included; an
    unterminated one runs to the end of the text."""
    depth, position = 0, start
    while marker := BLOCK_MARKER.search(text, position):
        depth += 1 if marker[0] == "/*" else -1
        position = marker.end()
        if depth == 0:
            return position
    return len(text)


BLOCK_MARKER = re.compile(r"/\*|\*/")


def literal_spans(text: str) -> Iterator[tuple[int, int]]:
    """Each comment and literal of a Rust text, as (start, end). The search restarts
    after each, so a quote inside a nested block comment opens no string (#1221)."""
    position = 0
    while match := LITERAL.search(text, position):
        start, end = match.span()
        if match[0] == "/*":
            end = block_comment_end(text, start)
        yield start, end
        position = end


def strip_comments(text: str) -> str:
    """`text` without its comments, each block comment leaving a space; literals kept."""
    out, position = [], 0
    for start, end in literal_spans(text):
        if text.startswith(("//", "/*"), start):
            out.append(text[position:start])
            out.append(" " if text.startswith("/*", start) else "")
            position = end
    out.append(text[position:])
    return "".join(out)


def _blank_non_newlines(text: str) -> str:
    """Replace every non-newline character with a space, preserving offsets and newlines."""
    if "\n" not in text:
        return " " * len(text)
    return "\n".join(" " * len(line) for line in text.split("\n"))


def mask_source(text: str) -> tuple[str, str]:
    """Return (comment-masked text, comment-and-literal-masked text) in one scan."""
    uncommented, code, position = [], [], 0
    for start, end in literal_spans(text):
        chunk = text[position:start]
        spaces = _blank_non_newlines(text[start:end])
        code.append(chunk)
        code.append(spaces)
        if text.startswith(("//", "/*"), start):
            uncommented.append(chunk)
            uncommented.append(spaces)
        else:
            uncommented.append(text[position:end])
        position = end
    tail = text[position:]
    code.append(tail)
    uncommented.append(tail)
    return "".join(uncommented), "".join(code)


def masked_rust_sources(root: Path) -> list[tuple[Path, str, str]]:
    """(path, comment-masked text, code-masked text) for every Rust source file."""
    return [
        (path, *mask_source(path.read_text(encoding="utf-8")))
        for path in rust_source_paths(root)
    ]


def code_mask(text: str) -> str:
    """`text` with each comment and literal blanked, offsets kept."""
    out, position = [], 0
    for start, end in literal_spans(text):
        out.append(text[position:start])
        out.append(_blank_non_newlines(text[start:end]))
        position = end
    out.append(text[position:])
    return "".join(out)


BRACE_PAIRS = {
    "{": re.compile(r"[{}]"),
    "(": re.compile(r"[()]"),
    "[": re.compile(r"[\[\]]"),
}


def closing_brace(code: str, opening: int) -> int:
    """The index of the delimiter closing `code[opening]` (a brace, parenthesis
    or bracket) in masked code."""
    opener = code[opening]
    depth = 0
    for brace in BRACE_PAIRS[opener].finditer(code, opening):
        depth += 1 if brace[0] == opener else -1
        if depth == 0:
            return brace.start()
    raise ValueError("unbalanced braces in a Rust source")


def module_texts(
    source: str, module: str, code: str | None = None
) -> Iterator[tuple[str, str, str]]:
    """Each module of a source with its own text and masked code, its inline modules cut
    out and given under their own paths."""
    code = code_mask(source) if code is None else code
    own, masked, position = [], [], 0
    while match := INLINE_MOD.search(code, position):
        own.append(source[position : match.start()])
        masked.append(code[position : match.start()])
        close = closing_brace(code, match.end() - 1)
        child = f"{module}::{match[1]}" if module else match[1]
        inner = slice(match.end(), close)
        yield from module_texts(source[inner], child, code[inner])
        position = close + 1
    own.append(source[position:])
    masked.append(code[position:])
    yield module, "".join(own), "".join(masked)


def module_level(code: str, pattern: re.Pattern[str]) -> Iterator[str]:
    """The first group of each match of `pattern` outside any delimiter in a module's
    masked code: a `use` in a function body or a macro's token tree binds nothing at
    module level (#1221)."""
    depth, position = 0, 0
    for match in pattern.finditer(code):
        before = code[position : match.start()]
        depth += sum(map(before.count, "{([")) - sum(map(before.count, "})]"))
        position = match.start()
        if depth == 0:
            yield match[1]


# Macro invocations in braces: the forms `rust/openttd-kernels/build.rs` registers.
DELIMITER = re.compile(r"\blayouts!\s*\{|[{}()\[\]]")
TABLE_DELIMITER = re.compile(r"\bservice_table!\s*\{|[{}()\[\]]")


def _macro_bodies(
    delimiter: re.Pattern[str],
    source: str,
    code: str | None = None,
    uncommented: str | None = None,
) -> Iterator[str]:
    """Each item-level braced macro invocation's body, comments blanked, strings kept."""
    # Few sources invoke it, and following every bracket of the others is slow (#1452).
    if "layouts!" not in source:
        return
    if code is None or uncommented is None:
        uncommented, code = mask_source(source)
    modules = {match.end() - 1 for match in INLINE_MOD.finditer(code)}
    opaque: list[bool] = []
    skip_until = 0
    for match in delimiter.finditer(code):
        if match.start() < skip_until:
            continue
        token = match[0]
        if token in "{([":
            opaque.append(match.start() not in modules)
        elif token in "})]":
            if opaque:
                opaque.pop()
        else:
            close = closing_brace(code, match.end() - 1)
            if not any(opaque):
                yield uncommented[match.end() : close]
            skip_until = close + 1


def layout_bodies(
    source: str, code: str | None = None, uncommented: str | None = None
) -> Iterator[str]:
    """Each item-level `layouts!` invocation's body, with its comments blanked and its
    strings kept: found in masked code, so none in a comment or literal counts, and
    outside any delimiter but an inline module's, so none in another macro's input
    or a function body counts (#1221)."""
    yield from _macro_bodies(DELIMITER, source, code, uncommented)


def _service_table_spans(text: str, code: str) -> Iterator[tuple[str, str]]:
    """Each item-level `service_table!` invocation's `(text, code)` body pair."""
    if "service_table!" not in code:
        return
    modules = {match.end() - 1 for match in INLINE_MOD.finditer(code)}
    opaque: list[bool] = []
    skip_until = 0
    for match in TABLE_DELIMITER.finditer(code):
        if match.start() < skip_until:
            continue
        token = match[0]
        if token in "{([":
            opaque.append(match.start() not in modules)
        elif token in "})]":
            if opaque:
                opaque.pop()
        else:
            close = closing_brace(code, match.end() - 1)
            if not any(opaque):
                yield text[match.end() : close], code[match.end() : close]
            skip_until = close + 1


class _Cycle(Exception):
    """A module binding reached again while it is being followed."""


class Scalars:
    """Scalar wrappers and aliases by defining module, resolved as rustc resolves a field type.

    A path resolves by its module; a bare name to a definition in the record's own module,
    then to that module's `use` of the name, then to the crate's single definition. A `use`
    resolves in the module that declares it, and a module's `pub use` is followed.
    """

    def __init__(
        self,
        sources: list[tuple[Path, str]],
        root: Path,
        module_entries: list[tuple[str, str, str]] | None = None,
    ) -> None:
        self.types: dict[str, dict[str, str]] = defaultdict(dict)
        self.imports: dict[str, dict[str, tuple[str, str]]] = defaultdict(dict)
        self.modules: defaultdict[str, list[str]] = defaultdict(list)
        self.crate_roots: set[str] = {
            prefix for prefix, _ in crate_src_dirs(root) if prefix
        }
        self.known: set[str] = {""} | self.crate_roots
        entries = (
            module_entries
            if module_entries is not None
            else (
                entry
                for path, source in sources
                for entry in module_texts(source, module_path(path, root))
            )
        )
        for module, _, code in entries:
            self.known.add(module)
            for name, inner in TRANSPARENT.findall(code) + ALIAS.findall(code):
                self.types[module][name] = inner
                self.modules[name].append(module)
            for tree in module_level(code, USE):
                for local, full in use_tree("", re.sub(r"\s+", " ", tree)):
                    self.imports[module][local] = (module, full)

    def absolute(
        self,
        module: str,
        path: str,
        following: frozenset[tuple[str, str]] = frozenset(),
    ) -> tuple[str, str]:
        """The module and name a path written in `module` names, before any reexport of
        the name; each module segment follows its binding, a module `use` included.

        A binding reached again while it is being followed (`use rail::rail;` beside
        `mod rail`, importing a function or written in a function body) is no module
        binding: the segment names the module itself, as rustc reads it (#1221)."""
        *segments, name = path.split("::")
        parts = module.split("::") if module else []
        if segments and segments[0] == "crate":
            parts = [parts[0]] if parts and parts[0] in self.crate_roots else []
            segments = segments[1:]
        elif segments and segments[0] not in ("self", "super"):
            if "::".join([*parts, segments[0]]) not in self.known:
                parts = [] if segments[0] not in self.imports[module] else parts
        for segment in segments:
            current = "::".join(parts)
            if segment == "super":
                if len(parts) > 1 or (parts and parts[0] not in self.crate_roots):
                    parts = parts[:-1]
            elif segment != "self" and segment in self.imports[current]:
                parts = self.through(current, segment, parts, following)
            elif segment != "self":
                parts = [*parts, segment]
        return "::".join(parts), name

    def through(
        self,
        current: str,
        segment: str,
        parts: list[str],
        following: frozenset[tuple[str, str]],
    ) -> list[str]:
        """The module parts a segment's `use` binding names; one reached again while
        it is followed names the module itself."""
        key = (current, segment)
        if key in following:
            raise _Cycle(key)
        try:
            found = self.absolute(*self.imports[current][segment], following | {key})
        except _Cycle as cycle:
            if cycle.args[0] != key:
                raise
            return [*parts, segment]
        return [part for part in "::".join(found).split("::") if part]

    def definition(self, module: str, rust: str) -> tuple[str, str] | None:
        """The defining module and name of a type written in `module`, through imports and
        reexports, or None."""
        if "::" in rust:
            module, rust = self.absolute(module, rust)
        elif rust not in self.types[module] and rust not in self.imports[module]:
            candidates = sorted(set(self.modules[rust]))
            if len(candidates) > 1:
                raise ValueError(
                    f"ambiguous record field type: {rust} in " + ", ".join(candidates)
                )
            return (candidates[0], rust) if candidates else None
        seen: set[tuple[str, str]] = set()
        while (module, rust) not in seen:
            seen.add((module, rust))
            if rust in self.types[module]:
                return module, rust
            if rust not in self.imports[module]:
                return None
            module, rust = self.absolute(*self.imports[module][rust])
        return None

    def record(self, module: str, rust: str, records: dict[str, str]) -> str | None:
        """The C++ name of the record a type written in `module` names, by its final name,
        or None; a scalar the module binds is that scalar, whatever record shares its name."""
        if self.qualified_scalar(module, rust):
            return None
        return records.get(rust.split("::")[-1])

    def qualified_scalar(self, module: str, rust: str) -> bool:
        """Whether a type written in `module` is bound to a scalar wrapper or alias: by a
        path, or a bare name its module defines or imports."""
        bound = (
            "::" in rust or rust in self.types[module] or rust in self.imports[module]
        )
        return bound and self.definition(module, rust) is not None

    def resolve(self, module: str, rust: str) -> str:
        """The primitive a field type written in `module` carries, or the name unchanged."""
        seen: set[tuple[str, str]] = set()
        while rust not in PRIMITIVES:
            found = self.definition(module, rust)
            if found is None or found in seen:
                return rust
            seen.add(found)
            module, name = found
            rust = self.types[module][name]
        return rust


def record_blocks(text: str, code: str) -> Iterator[str]:
    """Each `shared_records!` block's body: found in the masked code, so none in a
    comment or literal counts, and read from the text, whose strings RECORD needs."""
    for match in RECORDS.finditer(code):
        yield text[match.start(1) : match.end(1)]


def _shared_record_defaults(
    root: Path,
    sources: list[tuple[Path, str]] | None,
    declared: list[Declaration] | None,
    module_entries: list[tuple[str, str, str]] | None,
) -> tuple[list[tuple[Path, str]], list[tuple[str, str, str]], list[Declaration]]:
    if sources is None:
        sources = rust_sources(root)
    if module_entries is None:
        module_entries = [
            pair
            for path, source in sources
            for pair in module_texts(source, module_path(path, root))
        ]
    if declared is None:
        declared = list(declarations(root))
    return sources, module_entries, list(declared)


def _read_native_headers(
    root: Path,
) -> tuple[dict[str, tuple[str, str]], dict[str, str]]:
    """Map native struct/typedef names in `src/rust/` to `(header_name, body)` and aliases."""
    headers: dict[str, tuple[str, str]] = {}
    aliases: dict[str, str] = {}
    rust_dir = root / "src/rust"
    if not rust_dir.is_dir():
        return headers, aliases
    for header in sorted(rust_dir.glob("*.h*")):
        source = header.read_text(encoding="utf-8")
        text = re.sub(r"//[^\n]*|/\*.*?\*/", "", source, flags=re.S)
        aliases.update(re.findall(r"using\s+(\w+)\s*=\s*([^;]+);", text))
        for tag, body, alias in HEADER_STRUCT.findall(text):
            headers[alias or tag] = (header.name, body)
    return headers, aliases


def _opaque_types(
    module_entries: list[tuple[str, str, str]],
) -> tuple[set[str], dict[tuple[str, str], str]]:
    names: set[str] = set()
    defs: dict[tuple[str, str], str] = {}
    for module, _, code in module_entries:
        for name in OPAQUE.findall(code):
            names.add(name)
            defs[(module, name)] = name
    return names, defs


def _skip_attrs(text: str, code: str, pos: int) -> int:
    while True:
        while pos < len(text) and text[pos].isspace():
            pos += 1
        if text.startswith("#[", pos):
            pos = closing_brace(code, pos + 1) + 1
            continue
        return pos


def _is_default_eq(code: str, index: int) -> bool:
    prev = code[index - 1] if index > 0 else ""
    nxt = code[index + 1] if index + 1 < len(code) else ""
    return prev not in "=!<>" and nxt not in "=>"


def _advance_default_state(
    body_code: str, index: int, angle: int, in_default: bool
) -> tuple[int, bool, bool]:
    """Update generic angle depth and default mode at top level; return `(angle, in_default, split)`."""
    char = body_code[index]
    result = (angle, in_default, False)
    if not in_default:
        if char == "<":
            result = (angle + 1, False, False)
        elif char == ">" and (
            index == 0 or body_code[index - 1 : index + 1] not in ("=>", "->")
        ):
            result = (angle - 1, False, False)
        elif angle == 0 and char == ",":
            result = (0, False, True)
        elif angle == 0 and char == "=" and _is_default_eq(body_code, index):
            result = (0, True, False)
    elif char == "<" and (
        angle > 0 or (index >= 2 and body_code[index - 2 : index] == "::")
    ):
        result = (angle + 1, True, False)
    elif char == ">" and angle > 0:
        result = (angle - 1, True, False)
    elif char == "," and angle == 0:
        result = (0, False, True)
    return result


def _split_service_fields(body_text: str, body_code: str) -> list[tuple[str, str]]:
    """Split a `service_table!` struct body at top-level commas, ignoring defaults."""
    fields: list[tuple[str, str]] = []
    delim = angle = start = 0
    in_default = False
    for i, char in enumerate(body_code):
        if char in "{[(":
            delim += 1
        elif char in "}])":
            delim -= 1
        elif delim == 0:
            angle, in_default, split = _advance_default_state(
                body_code, i, angle, in_default
            )
            if split:
                fields.append((body_text[start:i], body_code[start:i]))
                start = i + 1
    fields.append((body_text[start:], body_code[start:]))
    return [(text, code) for text, code in fields if text.strip()]


def _service_field_bounds(code: str, start: int) -> tuple[int | None, int | None]:
    arrow = eq = None
    delim = angle = 0
    for i in range(start, len(code)):
        ch = code[i]
        if ch in "{[(":
            delim += 1
        elif ch in "}])":
            delim -= 1
        elif delim != 0:
            continue
        elif ch == "<":
            angle += 1
        elif ch == ">" and (i == 0 or code[i - 1 : i + 1] not in ("=>", "->")):
            angle -= 1
        elif angle == 0 and arrow is None and code[i : i + 2] == "=>":
            arrow = i
        elif angle == 0 and ch == "=" and _is_default_eq(code, i):
            eq = i
            break
    return arrow, eq


def _read_native_tags(root: Path) -> dict[str, str]:
    """Map unambiguous C++ `class`/`struct` keys found in `src/**/*.h*` (excluding tests)."""
    src_dir = root / "src"
    if not src_dir.is_dir():
        return {}
    defs: dict[str, str] = {}
    def_conflicts: set[str] = set()
    fwds: dict[str, set[str]] = defaultdict(set)
    for header in sorted(src_dir.rglob("*.h*")):
        if header.suffix not in (".h", ".hpp") or "tests" in header.parts:
            continue
        source = header.read_text(encoding="utf-8", errors="ignore")
        text = re.sub(r"//[^\n]*|/\*.*?\*/", "", source, flags=re.S)
        for tag, name in NATIVE_TYPE_DEF.findall(text):
            if name in defs and defs[name] != tag:
                def_conflicts.add(name)
            else:
                defs[name] = tag
        for tag, name in NATIVE_TYPE_FWD.findall(text):
            fwds[name].add(tag)
    tags = {name: tag for name, tag in defs.items() if name not in def_conflicts}
    for name, seen in fwds.items():
        if name not in defs and name not in def_conflicts and len(seen) == 1:
            tags[name] = next(iter(seen))
    return tags


def _strip_param_name(arg: str) -> str:
    """Drop an optional Rust parameter name (`name: Type`) from a callback parameter."""
    return PARAM_NAME.sub("", arg.strip(), count=1)


def _parse_pointee_tag_map(tag_raw: str, cpp: str, name: str) -> dict[str, str]:
    inner = tag_raw[1:-1].strip()
    entries = split_fields(inner) if inner else []
    if not entries:
        raise ValueError(
            f"invalid service table field annotation: {cpp}.{name}: {tag_raw}"
        )
    parsed: dict[str, str] = {}
    for item in entries:
        pair = re.fullmatch(r"(\w+)\s*:\s*(\w+)", item.strip())
        if not pair or pair[1] in parsed:
            raise ValueError(
                f"invalid service table field annotation: {cpp}.{name}: {tag_raw}"
            )
        parsed[pair[1]] = pair[2]
    return parsed


def _parse_service_field(
    field_text: str, field_code: str, cpp: str
) -> tuple[str, str, str | dict[str, str] | None, str | None]:
    pos = _skip_attrs(field_text, field_code, 0)
    match = re.match(r"pub\s+(?:r#)?(\w+)\s*:", field_code[pos:])
    if not match:
        raise ValueError(f"invalid service table field: {cpp}: {field_text.strip()}")
    name = match[1]
    rest = pos + match.end()
    arrow, eq = _service_field_bounds(field_code, rest)
    end = eq if eq is not None else len(field_code)
    native_override: str | None = None
    pointee_tag: str | dict[str, str] | None = None
    if arrow is not None:
        rust_type = field_text[rest:arrow].strip()
        tag_raw = field_text[arrow + 2 : end].strip()
        quoted = re.fullmatch(r'"([^"]+)"', tag_raw)
        if quoted:
            native_override = quoted[1]
        elif re.fullmatch(r"\w+", tag_raw):
            pointee_tag = tag_raw
        elif tag_raw.startswith("(") and tag_raw.endswith(")"):
            pointee_tag = _parse_pointee_tag_map(tag_raw, cpp, name)
        else:
            raise ValueError(
                f"invalid service table field annotation: {cpp}.{name}: {tag_raw}"
            )
    else:
        rust_type = field_text[rest:end].strip()
    if not rust_type:
        raise ValueError(f"invalid service table field: {cpp}.{name}")
    return name, rust_type, pointee_tag, native_override


def _raw_shared_records(
    module_entries: list[tuple[str, str, str]],
) -> list[tuple[str, str, str, str, str, str]]:
    found: list[tuple[str, str, str, str, str, str]] = []
    for module, text, code in module_entries:
        for block in record_blocks(text, code):
            block = re.sub(r"#\[[^\]]*\]", "", block)
            found += [
                (cpp, group, rust, _resolve_default(body, param, default), kind, module)
                for cpp, group, kind, rust, param, default, body in RECORD.findall(
                    block
                )
            ]
    return found


def _resolve_default(body: str, param: str, default: str) -> str:
    """A record's fields with its type parameter (`Name<T = Default>`) as the default."""
    if not param:
        return body
    return re.sub(rf"(:\s*){param}\b(?!\s*::)", lambda m: m[1] + default, body)


def _table_fields_with_offsets(
    body_text: str, body_code: str, cpp: str, body_start: int
) -> Iterator[tuple[str, str, int]]:
    field_pos = 0
    for field_text, field_code in _split_service_fields(body_text, body_code):
        offset = body_text.find(field_text, field_pos)
        field_pos = offset + len(field_text)
        start = _skip_attrs(field_text, field_code, 0)
        raw_match = re.match(r"pub\s+((?:r#)?\w+)\s*:", field_code[start:])
        if not raw_match:
            continue
        _, rust_type, _, _ = _parse_service_field(field_text, field_code, cpp)
        yield raw_match[1], rust_type, body_start + offset + start


def service_table_fields_in_block(
    block_text: str, block_code: str
) -> Iterator[tuple[str, str, int]]:
    """Yield `(rust_name, rust_type, offset)` for fields in a `service_table!` body."""
    pos = _skip_attrs(block_text, block_code, 0)
    fn_match = re.match(r"fn\s+\w+\s*;", block_code[pos:])
    if not fn_match:
        return
    pos += fn_match.end()
    while True:
        pos = _skip_attrs(block_text, block_code, pos)
        if pos >= len(block_text):
            break
        header = SERVICE_TABLE_HEADER.match(block_text, pos)
        if not header:
            break
        brace = header.end() - 1
        close = closing_brace(block_code, brace)
        body_start = brace + 1
        yield from _table_fields_with_offsets(
            block_text[body_start:close],
            block_code[body_start:close],
            header[1],
            body_start,
        )
        pos = close + 1


def _raw_service_tables(
    module_entries: list[tuple[str, str, str]],
) -> list[tuple[str, str, str, str, str, str]]:
    found: list[tuple[str, str, str, str, str, str]] = []
    for module, text, code in module_entries:
        for block_text, block_code in _service_table_spans(text, code):
            pos = _skip_attrs(block_text, block_code, 0)
            fn_match = re.match(r"fn\s+\w+\s*;", block_code[pos:])
            if not fn_match:
                raise ValueError(f"invalid service_table! header in {module}")
            pos += fn_match.end()
            while True:
                pos = _skip_attrs(block_text, block_code, pos)
                if pos >= len(block_text):
                    break
                header = SERVICE_TABLE_HEADER.match(block_text, pos)
                if not header:
                    raise ValueError(
                        f"invalid service_table! entry in {module}: "
                        f"{block_text[pos : pos + 60]!r}"
                    )
                brace = header.end() - 1
                close = closing_brace(block_code, brace)
                found.append(
                    (
                        header[1],
                        header[2],
                        header[3],
                        block_text[brace + 1 : close],
                        block_code[brace + 1 : close],
                        module,
                    )
                )
                pos = close + 1
    return found


def _resolve_decl_key(
    scalars: Scalars, module: str, rust: str
) -> tuple[str, str] | None:
    if not re.fullmatch(r"[\w:]+", rust):
        return None
    if "::" in rust:
        mod, name = scalars.absolute(module, rust)
    elif rust in scalars.imports[module]:
        mod, name = scalars.absolute(*scalars.imports[module][rust])
    else:
        return module, rust
    seen: set[tuple[str, str]] = set()
    while (mod, name) not in seen:
        seen.add((mod, name))
        if name in scalars.imports[mod]:
            mod, name = scalars.absolute(*scalars.imports[mod][name])
            continue
        return mod, name
    return None


def _layout_modules(
    module_entries: list[tuple[str, str, str]],
) -> dict[str, str]:
    result: dict[str, str] = {}
    for module, text, code in module_entries:
        for body in layout_bodies(text, code, text):
            for name, *_ in DECLARATION.findall(body):
                result[name] = module
    return result


def _register_type(
    type_map: dict[tuple[str, str], TypeInfo],
    ambiguous: set[tuple[str, str]],
    key: tuple[str, str] | None,
    info: TypeInfo,
) -> None:
    if key is None:
        return
    existing = type_map.get(key)
    if existing is not None and existing.cpp != info.cpp:
        ambiguous.add(key)
    else:
        type_map[key] = info


def _register_prefixes(
    type_map: dict[tuple[str, str], TypeInfo],
    ambiguous: set[tuple[str, str]],
    module_entries: list[tuple[str, str, str]],
) -> None:
    """A pointer to a record's Rust extension is a pointer to the record in C++."""
    for module, _, code in module_entries:
        for extension, record in DECLARED_PREFIX.findall(code):
            info = type_map.get((module, record))
            if info is None or info.kind != "record":
                raise ValueError(f"declared prefix is no record: {module}::{record}")
            _register_type(
                type_map, ambiguous, (module, extension), info._replace(kind="prefix")
            )


def _build_abi_index(
    sources: list[tuple[Path, str]],
    root: Path,
    module_entries: list[tuple[str, str, str]],
    declared: list[Declaration],
    headers: dict[str, tuple[str, str]] | None = None,
) -> _AbiIndex:
    """Validate unique C++ names across all three macros and build `(module, rust)` index."""
    scalars = Scalars(sources, root, module_entries=module_entries)
    if headers is None:
        headers, _ = _read_native_headers(root)
    shared_raw = _raw_shared_records(module_entries)
    table_raw = _raw_service_tables(module_entries)
    decl_modules = _layout_modules(module_entries)
    owners: dict[str, str] = {}
    for cpp, kind in (
        *((decl.cpp, "layouts!") for decl in declared),
        *((cpp, "shared_records!") for cpp, *_ in shared_raw),
        *((cpp, "service_table!") for cpp, *_ in table_raw),
    ):
        if cpp in owners:
            raise ValueError(
                f"duplicate ABI type across {owners[cpp]} and {kind}: {cpp}"
            )
        owners[cpp] = kind
    type_map: dict[tuple[str, str], TypeInfo] = {}
    ambiguous: set[tuple[str, str]] = set()
    # Register Rust-owned definitions (`shared_records!`, `service_table!`) before
    # `layouts!` so a native mirror layout (e.g. `LinkGraphSettings`) does not make
    # the Rust-defined record ambiguous.
    for cpp, group, rust, _, kind, module in shared_raw:
        _register_type(
            type_map,
            ambiguous,
            (module, rust),
            TypeInfo(cpp, "record", f"abi-record-{group}.h", kind),
        )
    for cpp, group, rust, _, _, module in table_raw:
        _register_type(
            type_map,
            ambiguous,
            (module, rust),
            TypeInfo(cpp, "table", f"abi-table-{group}.h"),
        )
    _register_prefixes(type_map, ambiguous, module_entries)
    primary = set(type_map)
    native_tags = _read_native_tags(root)
    for decl in declared:
        header = headers[decl.cpp][0] if decl.cpp in headers else ""
        key = _resolve_decl_key(scalars, decl_modules.get(decl.cpp, ""), decl.rust)
        if key in primary:
            continue
        _register_type(
            type_map,
            ambiguous,
            key,
            TypeInfo(decl.cpp, "layout", header, native_tags.get(decl.cpp, "struct")),
        )
    opaque_names, opaque_defs = _opaque_types(module_entries)
    return _AbiIndex(
        scalars,
        headers,
        declared,
        shared_raw,
        table_raw,
        type_map,
        ambiguous,
        opaque_names,
        opaque_defs,
        native_tags,
    )


class _TypeLowerer:
    """Resolve and lower Rust types using module-qualified ABI and scalar tables."""

    def __init__(self, index: _AbiIndex, opaque_tags: dict[str, str]) -> None:
        self.scalars = index.scalars
        self.type_map = index.type_map
        self.ambiguous = index.ambiguous
        self.opaque_names = index.opaque_names
        self.opaque_defs = index.opaque_defs
        self.native_tags = index.native_tags
        self.opaque_tags = opaque_tags
        self._name_candidates: defaultdict[str, list[TypeInfo]] = defaultdict(list)
        for (_, rust), info in index.type_map.items():
            self._name_candidates[rust].append(info)
        self.includes: set[str] = set()
        self.forward_decls: dict[str, str] = {}
        self._defer_opaque: list[str] | None = None
        self._tag_overrides: dict[str, str] = {}
        self._matched_overrides: set[str] = set()

    def _lookup_chain(self, module: str, name: str) -> TypeInfo | None:
        seen: set[tuple[str, str]] = set()
        while (module, name) not in seen:
            seen.add((module, name))
            if (module, name) in self.type_map:
                if (module, name) in self.ambiguous:
                    raise ValueError(f"ambiguous ABI type: {module}::{name}")
                return self.type_map[(module, name)]
            if name in self.scalars.types[module]:
                return None
            if name not in self.scalars.imports[module]:
                return None
            module, name = self.scalars.absolute(*self.scalars.imports[module][name])
        return None

    def resolve_type(self, module: str, rust: str) -> TypeInfo | None:
        rust = rust.strip()
        if "::" in rust:
            return self._lookup_chain(*self.scalars.absolute(module, rust))
        if (module, rust) in self.type_map:
            if (module, rust) in self.ambiguous:
                raise ValueError(f"ambiguous ABI type: {module}::{rust}")
            return self.type_map[(module, rust)]
        if rust in self.scalars.types[module]:
            return None
        if rust in self.scalars.imports[module]:
            return self._lookup_chain(
                *self.scalars.absolute(*self.scalars.imports[module][rust])
            )
        if rust in self.scalars.modules:
            return None
        candidates = self._name_candidates.get(rust, [])
        if len(candidates) > 1:
            raise ValueError(f"ambiguous ABI type: {rust}")
        return candidates[0] if candidates else None

    def _follow_opaque_import(self, module: str, rust: str) -> str | None:
        seen: set[tuple[str, str]] = set()
        cur = self.scalars.absolute(*self.scalars.imports[module][rust])
        while cur not in seen:
            seen.add(cur)
            if cur in self.opaque_defs:
                return self.opaque_defs[cur]
            if cur[1] in self.scalars.types[cur[0]]:
                return None
            if cur[1] not in self.scalars.imports[cur[0]]:
                break
            cur = self.scalars.absolute(*self.scalars.imports[cur[0]][cur[1]])
        return None

    def resolve_opaque(self, module: str, rust: str) -> str | None:
        rust = rust.strip()
        if self.scalars.qualified_scalar(module, rust):
            return None
        if "::" in rust:
            return self.opaque_defs.get(self.scalars.absolute(module, rust))
        if (module, rust) in self.opaque_defs:
            return self.opaque_defs[(module, rust)]
        if rust in self.scalars.imports[module]:
            return self._follow_opaque_import(module, rust)
        name = rust.split("::")[-1]
        return name if name in self.opaque_names else None

    def _record_opaque_tag(self, target: str, explicit_tag: str | None) -> str:
        if self._defer_opaque is not None and explicit_tag is None:
            self._defer_opaque.append(target)
            return ""
        if explicit_tag is None and target in self._tag_overrides:
            explicit_tag = self._tag_overrides[target]
            self._matched_overrides.add(target)
        native_tag = self.native_tags.get(target)
        if explicit_tag is not None:
            if explicit_tag not in ("class", "struct"):
                raise ValueError(f"unsupported pointee tag: {explicit_tag}")
            if native_tag is not None and native_tag != explicit_tag:
                raise ValueError(
                    f"conflicting pointee tags: {target} ({explicit_tag} vs native {native_tag})"
                )
            tag = explicit_tag
        else:
            tag = native_tag or "struct"
        if self.opaque_tags.setdefault(target, tag) != tag:
            raise ValueError(f"conflicting pointee tags: {target}")
        self.forward_decls[target] = tag
        return tag

    def callback_parts(self, rust: str, module: str) -> tuple[str, str, bool] | None:
        rust = rust.strip()
        option = OPTION.fullmatch(rust)
        is_optional = option is not None
        if option is not None:
            rust = option[1].strip()
        match = CALLBACK.fullmatch(rust)
        if not match:
            return None
        args = ", ".join(
            self.native(_strip_param_name(arg), module)
            for arg in split_fields(match[1])
        )
        ret = match[2].strip() if match[2] else ""
        result = self.native(ret, module) if ret and ret != "()" else "void"
        return result, args, is_optional

    def _lower_single_tag_callback(
        self, rust: str, module: str, pointee_tag: str, cpp: str, name: str
    ) -> tuple[str, str, bool] | None:
        if pointee_tag not in ("class", "struct"):
            raise ValueError(f"unsupported pointee tag: {pointee_tag}")
        deferred: list[str] = []
        self._defer_opaque = deferred
        try:
            callback = self.callback_parts(rust, module)
        finally:
            self._defer_opaque = None
        if callback is None:
            return None
        distinct = list(dict.fromkeys(deferred))
        if not distinct:
            raise ValueError(f"pointee tag requires an opaque pointer: {cpp}.{name}")
        if len(distinct) > 1:
            raise ValueError(
                f"ambiguous pointee tag for {cpp}.{name}: {', '.join(distinct)}"
            )
        self._record_opaque_tag(distinct[0], pointee_tag)
        return callback

    def _lower_map_tag_callback(
        self, rust: str, module: str, pointee_tag: dict[str, str], cpp: str, name: str
    ) -> tuple[str, str, bool] | None:
        for tag in pointee_tag.values():
            if tag not in ("class", "struct"):
                raise ValueError(f"unsupported pointee tag: {tag}")
        self._tag_overrides = pointee_tag
        self._matched_overrides = set()
        try:
            callback = self.callback_parts(rust, module)
            matched = set(self._matched_overrides)
        finally:
            self._tag_overrides = {}
            self._matched_overrides = set()
        if callback is None:
            return None
        unused = sorted(set(pointee_tag) - matched)
        if unused:
            raise ValueError(
                f"pointee tag requires an opaque pointer: {cpp}.{name} ({', '.join(unused)})"
            )
        return callback

    def lower_callback_field(
        self,
        rust: str,
        module: str,
        pointee_tag: str | dict[str, str] | None,
        cpp: str,
        name: str,
    ) -> tuple[str, str, bool] | None:
        if pointee_tag is None:
            return self.callback_parts(rust, module)
        if isinstance(pointee_tag, str):
            return self._lower_single_tag_callback(rust, module, pointee_tag, cpp, name)
        return self._lower_map_tag_callback(rust, module, pointee_tag, cpp, name)

    def pointer_target(
        self, written: str, module: str, is_const: bool, explicit_tag: str | None = None
    ) -> tuple[str, str | None]:
        prefix = "const " if is_const else ""
        info = self.resolve_type(module, written)
        if info is not None:
            if explicit_tag is not None:
                raise ValueError(f"pointee tag requires an opaque pointer: {written}")
            self.forward_decls[info.cpp] = info.tag
            return f"{prefix}{info.cpp} *", info.tag
        opaque = self.resolve_opaque(module, written)
        if opaque is not None:
            tag = self._record_opaque_tag(opaque, explicit_tag)
            return f"{prefix}{opaque} *", tag
        if explicit_tag is not None:
            raise ValueError(f"pointee tag requires an opaque pointer: {written}")
        inner = self.native(written, module)
        if inner.endswith("*"):
            suffix = "const *" if is_const else "*"
            return f"{inner}{suffix}", None
        return f"{prefix}{inner} *", None

    def native(self, rust: str, module: str) -> str:
        rust = rust.strip()
        callback = self.callback_parts(rust, module)
        if callback is not None:
            sep = "" if callback[0].endswith("*") else " "
            return f"{callback[0]}{sep}(*)({callback[1]}) noexcept"
        ref = STATIC_REF.fullmatch(rust)
        if ref:
            return self.pointer_target(ref[2], module, ref[1] is None)[0]
        pointer = re.fullmatch(r"\*(mut|const)\s+(.+)", rust, re.S)
        if pointer:
            return self.pointer_target(pointer[2], module, pointer[1] == "const")[0]
        info = self.resolve_type(module, rust)
        if info is not None:
            if info.kind == "prefix":
                raise ValueError(f"only a pointer to {rust} crosses to C++")
            if info.header:
                self.includes.add(info.header)
            return info.cpp
        scalar = self.scalars.resolve(module, rust).split("::")[-1]
        if scalar not in PRIMITIVES:
            raise ValueError(f"unsupported service table type: {scalar}")
        return PRIMITIVES[scalar]


def _check_sorted_fields(cpp: str, fields: list[TableField]) -> None:
    names = [field.name for field in fields]
    for first, second in pairwise(names):
        if second == first:
            raise ValueError(f"duplicate service_table! field in {cpp}: {second}")
        if second < first:
            raise ValueError(
                f"unsorted service_table! fields in {cpp}: {second} sorts before {first}"
            )


def _lower_service_table(
    entry: tuple[str, str, str, str, str, str],
    index: _AbiIndex,
    opaque_tags: dict[str, str],
) -> ServiceTable:
    cpp, group, rust, body_text, body_code, module = entry
    lowerer = _TypeLowerer(index, opaque_tags)
    fields: list[TableField] = []
    for field_text, field_code in _split_service_fields(body_text, body_code):
        name, rust_type, pointee_tag, native_override = _parse_service_field(
            field_text, field_code, cpp
        )
        if native_override is not None:
            fields.append(TableField(name, native_override, False))
            continue
        callback = lowerer.lower_callback_field(
            rust_type, module, pointee_tag, cpp, name
        )
        if callback is not None:
            sep = "" if callback[0].endswith("*") else " "
            fields.append(
                TableField(
                    name,
                    f"{callback[0]}{sep}(*)({callback[1]}) noexcept",
                    True,
                    (callback[0], callback[1]),
                    callback[2],
                )
            )
            continue
        if isinstance(pointee_tag, dict):
            raise ValueError(f"pointee tag map requires a callback: {cpp}.{name}")
        ref = STATIC_REF.fullmatch(rust_type)
        pointer = re.fullmatch(r"\*(mut|const)\s+(.+)", rust_type, re.S)
        if ref is not None:
            cpp_type, _ = lowerer.pointer_target(
                ref[2], module, ref[1] is None, pointee_tag
            )
            fields.append(TableField(name, cpp_type, False))
            continue
        if pointer is not None:
            cpp_type, _ = lowerer.pointer_target(
                pointer[2], module, pointer[1] == "const", pointee_tag
            )
            fields.append(TableField(name, cpp_type, False))
            continue
        if pointee_tag is not None:
            raise ValueError(f"pointee tag requires an opaque pointer: {cpp}.{name}")
        fields.append(TableField(name, lowerer.native(rust_type, module), False))
    _check_sorted_fields(cpp, fields)
    return ServiceTable(
        cpp,
        group,
        rust,
        fields,
        tuple(sorted(lowerer.includes)),
        tuple(sorted(lowerer.forward_decls.items())),
    )


def _service_table_defaults(
    root: Path,
    sources: list[tuple[Path, str]] | None,
    declared: list[Declaration] | None,
    module_entries: list[tuple[str, str, str]] | None,
) -> tuple[
    list[tuple[Path, str]],
    list[Declaration],
    list[tuple[str, str, str]],
]:
    if module_entries is None:
        masked = masked_rust_sources(root)
        sources = [(path, uncommented) for path, uncommented, _ in masked]
        module_entries = [
            pair
            for path, uncommented, code in masked
            for pair in module_texts(uncommented, module_path(path, root), code)
        ]
        if declared is None:
            declared = list(declarations(root, masked))
    elif sources is None:
        sources = rust_sources(root)
    if declared is None:
        declared = list(declarations(root))
    return sources, declared, module_entries


def service_tables(
    root: Path = ROOT,
    *,
    sources: list[tuple[Path, str]] | None = None,
    declared: list[Declaration] | None = None,
    module_entries: list[tuple[str, str, str]] | None = None,
    index: _AbiIndex | None = None,
) -> list[ServiceTable]:
    """Parsed, sorted and lowered `service_table!` declarations across workspace crates."""
    if index is None:
        sources, declared, module_entries = _service_table_defaults(
            root, sources, declared, module_entries
        )
        index = _build_abi_index(sources, root, module_entries, declared)
    opaque_tags: dict[str, str] = {}
    return [
        _lower_service_table(entry, index, opaque_tags)
        for entry in sorted(index.table_raw)
    ]


def table_header(group: str, entries: list[ServiceTable]) -> list[str]:
    """One self-contained C++ header declaring a group's service tables."""
    own_header = f"abi-table-{group}.h"
    includes = sorted(
        {inc for entry in entries for inc in entry.includes if inc != own_header}
    )
    defined = {entry.cpp for entry in entries}
    referenced_defined = {
        name for entry in entries for name, _ in entry.forward_decls if name in defined
    }
    forward_decls = sorted(
        {
            (name, tag)
            for entry in entries
            for name, tag in entry.forward_decls
            if name not in defined
        }
    )
    lines = [
        f"/* Generated by tools/generate-abi.py from Rust service_table! ({group}). */",
        "#pragma once",
        "#include <cstddef>",
        "#include <cstdint>",
        '#include "service_defaults.hpp"',
    ]
    lines += [f'#include "{inc}"' for inc in includes]
    lines += [f"{tag} {name};" for name, tag in forward_decls]
    lines += [f"struct {name};" for name in sorted(referenced_defined)]
    for entry in entries:
        lines.append(f"struct {entry.cpp} {{")
        for field in entry.fields:
            if field.is_callback and field.callback_sig is not None:
                ret, args = field.callback_sig
                sep = "" if ret.endswith("*") else " "
                default = (
                    "= nullptr"
                    if field.is_optional
                    else f"OPENTTD_SERVICE_DEFAULT({field.name})"
                )
                lines.append(f"\t{ret}{sep}(*{field.name})({args}) noexcept {default};")
            else:
                sep = "" if field.cpp_type.endswith("*") else " "
                lines.append(f"\t{field.cpp_type}{sep}{field.name};")
        lines.append("};")
    return lines


def _emit_table_fragments(
    output: defaultdict[str, list[str]], tables: list[ServiceTable]
) -> dict[str, list[ServiceTable]]:
    tables_by_group: defaultdict[str, list[ServiceTable]] = defaultdict(list)
    for table in tables:
        tables_by_group[table.group].append(table)
        values = [f"sizeof({table.cpp})", f"alignof({table.cpp})"]
        for field in table.fields:
            values += [
                f"offsetof({table.cpp}, {field.name})",
                f"sizeof({table.cpp}::{field.name})",
            ]
        output[f"abi-layout-{table.group}.inc"].append(
            f'Layout("{table.cpp}", {{{", ".join(values)}}});'
        )
        visitor = [
            "template <typename Visitor>",
            f"void AbiVisitMembers(const {table.cpp} &table, Visitor visit)",
            "{",
        ]
        visitor += [
            f'\tvisit("{field.name}", table.{field.name});'
            for field in table.fields
            if not field.is_optional
        ]
        visitor.append("}")
        output[f"abi-visit-{table.cpp}.hpp"].extend(visitor)
    for group, entries in sorted(tables_by_group.items()):
        output[f"abi-table-{group}.h"] = table_header(group, entries)
    return tables_by_group


def shared_records(
    root: Path = ROOT,
    sources: list[tuple[Path, str]] | None = None,
    declared: list[Declaration] | None = None,
    module_entries: list[tuple[str, str, str]] | None = None,
    *,
    index: _AbiIndex | None = None,
) -> list[SharedRecord]:
    """C++ name, group, Rust name and (field, C++ type) pairs of each shared record."""
    if index is None:
        sources, module_entries, declared = _shared_record_defaults(
            root, sources, declared, module_entries
        )
        index = _build_abi_index(sources, root, module_entries, declared)
    scalars, opaque, found = index.scalars, index.opaque_names, index.shared_raw
    names = {rust: cpp for cpp, _, rust, _, _, _ in found}
    lowerer = _TypeLowerer(index, {})

    def native(rust: str, module: str) -> str:
        rust = rust.strip()
        callback = re.fullmatch(
            r'(?:unsafe\s+)?extern\s+"C"\s+fn\((.*?)\)(?:\s*->\s*(.+))?', rust, re.S
        )
        if callback:
            arguments = ", ".join(
                native(_strip_param_name(argument), module)
                for argument in split_fields(callback[1])
            )
            result = native(callback[2], module) if callback[2] else "void"
            return f"{result} (OPENTTD_RUST_CALL *)({arguments}) noexcept"
        array = re.fullmatch(r"\[(.+);\s*([\w:]+)\s*\]", rust, re.S)
        if array:
            element = native(array[1], module)
            dimension = array[2].split("::")[-1]
            return re.sub(
                r"(\[.*\])?$", lambda m: f"[{dimension}]{m[0]}", element, count=1
            )
        pointer = re.fullmatch(r"\*(mut|const)\s+(.+)", rust)
        if pointer:
            written = pointer[2].strip()
            info = lowerer.resolve_type(module, written)
            opaque_name = lowerer.resolve_opaque(module, written)
            target = (
                info.cpp
                if info is not None
                else (
                    opaque_name if opaque_name is not None else native(written, module)
                )
            )
            return f"{'const ' if pointer[1] == 'const' else ''}{target} *"
        info = lowerer.resolve_type(module, rust)
        if info is not None and info.kind == "record":
            return info.cpp
        rust = scalars.resolve(module, rust).split("::")[-1]
        if rust not in PRIMITIVES:
            raise ValueError(f"unsupported record field type: {rust}")
        return PRIMITIVES[rust]

    type_tags = {info.cpp: info.tag for info in index.type_map.values()}
    result = []
    opaque_tags: dict[str, str] = {}
    for cpp, group, rust, body, kind, module in sorted(found):
        fields = []
        for field in split_fields(body):
            if field.count('"') % 2:
                raise ValueError(f"invalid record field: {cpp}: {field}")
            match = re.fullmatch(
                r'\s*pub\s+(?:r#)?(\w+)\s*:\s*(.+?)\s*(?:=>\s*(?:(\w+)|"([^"]+)"))?\s*',
                field,
                re.S,
            )
            if not match:
                raise ValueError(f"invalid record field: {cpp}: {field}")
            # A quoted native type names the C++ field type; the layout check compares sizes.
            cpp_type = match[4] or native(match[2], module)
            bounds = re.search(r"(?:\[\w+\])*$", cpp_type)
            dimensions = bounds[0] if bounds else ""
            cpp_type = cpp_type[: len(cpp_type) - len(dimensions)]
            if match[4]:
                fields.append(Field(match[1], cpp_type, None, dimensions))
                continue
            target = cpp_type.removeprefix("const ").removesuffix(" *")
            tag = match[3]
            if tag is not None and (
                not cpp_type.endswith(" *") or target not in opaque
            ):
                raise ValueError(
                    f"pointee tag requires an opaque pointer: {cpp}.{match[1]}"
                )
            if cpp_type.endswith(" *") and target in opaque:
                tag = tag or "struct"
                if tag not in ("class", "struct"):
                    raise ValueError(f"unsupported pointee tag: {tag}")
                if opaque_tags.setdefault(target, tag) != tag:
                    raise ValueError(f"conflicting pointee tags: {target}")
            if cpp_type.endswith(" *") and target in type_tags:
                tag = type_tags[target]
            fields.append(Field(match[1], cpp_type, tag, dimensions))
        result.append(SharedRecord(cpp, group, rust, fields, kind))
    if len(names) != len(found):
        raise ValueError("duplicate shared record")
    return result


def record_header(group: str, entries: list[SharedRecord]) -> list[str]:
    """One self-contained C++ header declaring a group's records in Rust order."""
    defined = {record.cpp for record in entries}
    opaque = {
        field.cpp_type.removeprefix("const ").removesuffix(" *"): field.pointee_tag
        for record in entries
        for field in record.fields
        if field.pointee_tag is not None
        and field.cpp_type.removeprefix("const ").removesuffix(" *") not in defined
    }
    lines = [
        f"/* Generated by tools/generate-abi.py from Rust shared_records! ({group}). */",
        "#pragma once",
        "#include <array>",
        "#include <cstddef>",
        "#include <cstdint>",
    ]
    lines += [f"{tag} {name};" for name, tag in sorted(opaque.items())]
    lines += [f"{record.kind} {record.cpp};" for record in sorted(entries)]
    records = {record.cpp: record for record in entries}
    emitted: set[str] = set()

    def emit(record: SharedRecord, active: set[str]) -> None:
        if record.cpp in emitted:
            return
        if record.cpp in active:
            raise ValueError(f"recursive value record: {record.cpp}")
        for field in record.fields:
            if field.cpp_type in records:
                emit(records[field.cpp_type], active | {record.cpp})
        # Quoted native field types are declared by the includer.
        lines.append(f"{record.kind} {record.cpp} {{")
        for field in record.fields:
            if "(OPENTTD_RUST_CALL *)" in field.cpp_type:
                declaration = field.cpp_type.replace(
                    "(OPENTTD_RUST_CALL *)", f"(OPENTTD_RUST_CALL *{field.name})"
                )
            else:
                declaration = f"{field.cpp_type}{'' if field.cpp_type.endswith('*') else ' '}{field.name}{field.dimensions}"
            lines.append(f"\t{declaration};")
        lines.append("};")
        emitted.add(record.cpp)

    for record in entries:
        emit(record, set())
    return lines


def _declaration_bodies(
    root: Path,
    masked_sources: list[tuple[Path, str, str]] | None,
) -> Iterator[str]:
    if masked_sources is None:
        for path in rust_source_paths(root):
            source = path.read_text(encoding="utf-8")
            if "layouts! {" in source:
                yield from layout_bodies(source)
        return
    for _, uncommented, code in masked_sources:
        if "layouts! {" in code:
            yield from layout_bodies(uncommented, code, uncommented)


def declarations(
    root: Path = ROOT,
    masked_sources: list[tuple[Path, str, str]] | None = None,
) -> Iterator[Declaration]:
    """Yield C++ name, probe group, Rust type, field pairs and optional width."""
    seen = set()
    for body_text in _declaration_bodies(root, masked_sources):
        for name, group, rust, body, width, width_type in DECLARATION.findall(
            body_text
        ):
            if name in seen:
                raise ValueError(f"duplicate ABI type: {name}")
            seen.add(name)
            fields = []
            for field in filter(str.strip, body.split(",")):
                pair = [part.strip() for part in field.split("=>")]
                if not all(re.fullmatch(r"(?:r#)?\w+", part) for part in pair):
                    raise ValueError(f"invalid ABI field: {field}")
                fields.append(AbiField(pair[0], pair[-1]))
            if len(fields) != len({cpp for _, cpp in fields}):
                raise ValueError(f"duplicate C++ fields: {name}")
            if width and width not in dict(fields):
                raise ValueError(f"unknown width field: {name}.{width}")
            yield Declaration(name, group, rust.strip(), fields, width, width_type)
    if not seen:
        raise ValueError("no ABI declarations")


def _emit_layout_fragments(
    output: defaultdict[str, list[str]],
    records: list[Declaration],
    headers: dict[str, tuple[str, str]],
    aliases: dict[str, str],
) -> None:
    for name, (_, body) in headers.items():
        if re.search(r"\(\s*(?:\w+\s+)?\*\w+\)\s*\(", body):
            if name not in {aliases.get(r[0], r[0]).split("<")[0] for r in records}:
                raise ValueError(f"callback table absent from Rust layouts: {name}")
    for name, group, _, fields, width, _ in records:
        values = [f"sizeof({name})", f"alignof({name})"]
        values += [f"offsetof({name}, {cpp})" for _, cpp in fields]
        if width:
            values.append(f"sizeof(decltype({name}::{dict(fields)[width]}))")
        output[f"abi-layout-{group}.inc"].append(
            f'Layout("{name}", {{{", ".join(values)}}});'
        )
        # Data pointers and scalar carriers never acquire callback defaults or checks.
        _, body = headers.get(aliases.get(name, name).split("<")[0], ("", ""))
        callbacks = re.findall(r"\(\s*(?:\w+\s+)?\*(\w+)\)\s*\(", body)
        if not callbacks:
            continue
        missing = set(callbacks) - {cpp for _, cpp in fields}
        if missing:
            raise ValueError(f"{name}: callbacks absent from Rust layout: {missing}")
        visitor = [
            "template <typename Visitor>",
            f"void AbiVisitMembers(const {name} &table, Visitor visit)",
            "{",
        ]
        visitor += [f'\tvisit("{cpp}", table.{cpp});' for _, cpp in fields]
        visitor.append("}")
        output[f"abi-visit-{name}.hpp"].extend(visitor)


def generate(root: Path = ROOT) -> dict[str, str]:
    """Fragments live only in the build directory; no generated inventory is checked in."""
    output: defaultdict[str, list[str]] = defaultdict(list)
    headers, aliases = _read_native_headers(root)
    masked = masked_rust_sources(root)
    # Sorted by C++ name, so the output does not depend on the hosting module.
    try:
        records = sorted(declarations(root, masked))
    except ValueError as error:
        if str(error) != "no ABI declarations":
            raise
        records = []
    _emit_layout_fragments(output, records, headers, aliases)
    shared: defaultdict[str, list[SharedRecord]] = defaultdict(list)
    sources = [(path, uncommented) for path, uncommented, _ in masked]
    texts = [
        pair
        for path, uncommented, code in masked
        for pair in module_texts(uncommented, module_path(path, root), code)
    ]
    index = _build_abi_index(sources, root, texts, records, headers)
    if not records and not index.shared_raw and not index.table_raw:
        raise ValueError("no ABI declarations")
    for record in shared_records(
        root, sources=sources, declared=records, module_entries=texts, index=index
    ):
        name, group, _, fields, _ = record
        shared[group].append(record)
        values = [f"sizeof({name})", f"alignof({name})"]
        for field in fields:
            values += [
                f"offsetof({name}, {field.name})",
                f"sizeof({name}::{field.name})",
            ]
        output[f"abi-layout-{group}.inc"].append(
            f'Layout("{name}", {{{", ".join(values)}}});'
        )
    for group, entries in sorted(shared.items()):
        output[f"abi-record-{group}.h"] = record_header(group, entries)
    tables_by_group = _emit_table_fragments(
        output,
        service_tables(
            root, sources=sources, declared=records, module_entries=texts, index=index
        ),
    )
    # Layout types need their declaring headers; component fragments add their own.
    output["abi-includes.inc"] = sorted(
        {
            f'#include "rust/{headers[name][0]}"'
            for name, *_ in records
            if name in headers
        }
        | {f'#include "abi-record-{group}.h"' for group in shared}
        | {f'#include "abi-table-{group}.h"' for group in tables_by_group}
    )
    # Component probe fragments, in file-name order; each registers itself.
    probes = sorted((root / "tools/migration/windows-abi").glob("*.inc"))
    output["abi-probes.inc"] = [
        f'#include "windows-abi/{path.name}"' for path in probes
    ]
    # Some groups need component-local native declarations or warning scope.
    # Keep those checks in their existing probes; register every other group in
    # Layouts(), including groups introduced by future shared records.
    component_layouts = {
        name
        for path in probes
        for name in re.findall(
            r'^\s*#include "(abi-layout-[^"\n]+\.inc)"', path.read_text(), re.M
        )
    }
    output["abi-layouts.inc"] = [
        f'#include "{name}"'
        for name in sorted(output)
        if name.startswith("abi-layout-") and name not in component_layouts
    ]
    # Reuse the schema's Layout calls to populate required names; the native
    # consumer supplies a name-only macro before including every group.
    output["abi-required-layouts.inc"] = [
        f'#include "{name}"'
        for name in sorted(output)
        if name.startswith("abi-layout-")
    ]
    return {name: "\n".join(lines) + "\n" for name, lines in output.items()}


def write_fragments(output: Path, fragments: dict[str, str]) -> None:
    """Retire obsolete fragments too, so an old include cannot hide a removed list."""
    output.mkdir(parents=True, exist_ok=True)
    for path in output.glob("abi-*"):
        if path.is_file() and path.name not in fragments:
            path.unlink()
    for name, contents in fragments.items():
        path = output / name
        if not path.exists() or path.read_text(encoding="utf-8") != contents:
            path.write_text(contents, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    write_fragments(args.output, generate())


if __name__ == "__main__":
    main()
