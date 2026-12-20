#!/usr/bin/env python3
"""Generate native ABI probes, typed service visitors and shared record declarations.

Fragments are rebuildable build outputs; Rust is the only field inventory.
"""

import argparse
import re
from collections import defaultdict
from collections.abc import Iterator
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
DECLARATION = re.compile(
    r'"([^"]+)"\s*\["([^"]+)"\]\s*=>\s*([^{}]+)\{([^{}]*)\}'
    r"\s*(?:width\s+(\w+)\s*:\s*([^;]+))?;"
)
RECORDS = re.compile(r"shared_records!\s*\{\s*fn\s+\w+\s*;(.*?)\n\}", re.S)
RECORD = re.compile(
    r'"([^"]+)"\s*\["([^"]+)"\]\s*=>\s*pub\s+(struct|union)\s+(\w+)\s*\{([^{}]*)\}'
)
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


def comment_mask(text: str) -> str:
    """`text` with each comment blanked, literals kept, offsets kept."""
    out, position = [], 0
    for start, end in literal_spans(text):
        if text.startswith(("//", "/*"), start):
            out.append(text[position:start])
            out.append(_blank_non_newlines(text[start:end]))
            position = end
    out.append(text[position:])
    return "".join(out)


# A `layouts!` invocation in braces: the form `rust/openttd-kernels/build.rs` registers.
LAYOUTS = re.compile(r"\blayouts!\s*\{")
DELIMITER = re.compile(r"\blayouts!\s*\{|[{}()\[\]]")


def layout_bodies(
    source: str, code: str | None = None, uncommented: str | None = None
) -> Iterator[str]:
    """Each item-level `layouts!` invocation's body, with its comments blanked and its
    strings kept: found in masked code, so none in a comment or literal counts, and
    outside any delimiter but an inline module's, so none in another macro's input
    or a function body counts (#1221)."""
    if code is None or uncommented is None:
        uncommented, code = mask_source(source)
    modules = {match.end() - 1 for match in INLINE_MOD.finditer(code)}
    opaque: list[bool] = []
    skip_until = 0
    for match in DELIMITER.finditer(code):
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
) -> tuple[list[tuple[Path, str]], list[tuple[str, str, str]], dict[str, str]]:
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
    return (
        sources,
        module_entries,
        {declaration.rust: declaration.cpp for declaration in declared},
    )


def shared_records(
    root: Path = ROOT,
    sources: list[tuple[Path, str]] | None = None,
    declared: list[Declaration] | None = None,
    module_entries: list[tuple[str, str, str]] | None = None,
) -> list[SharedRecord]:
    """C++ name, group, Rust name and (field, C++ type) pairs of each shared record."""
    sources, module_entries, pointer_names = _shared_record_defaults(
        root, sources, declared, module_entries
    )
    scalars = Scalars(sources, root, module_entries=module_entries)
    opaque: set[str] = set()
    for _, source in sources:
        opaque.update(OPAQUE.findall(source))
    found: list[tuple[str, str, str, str, str, str]] = []
    for module, text, code in module_entries:
        for block in record_blocks(text, code):
            block = re.sub(r"#\[[^\]]*\]", "", block)
            found += [
                (cpp, group, rust, body, kind, module)
                for cpp, group, kind, rust, body in RECORD.findall(block)
            ]
    names = {rust: cpp for cpp, _, rust, _, _, _ in found}
    pointer_names.update(names)

    def native(rust: str, module: str) -> str:
        rust = rust.strip()
        callback = re.fullmatch(
            r'(?:unsafe\s+)?extern\s+"C"\s+fn\((.*?)\)(?:\s*->\s*(.+))?', rust, re.S
        )
        if callback:
            arguments = ", ".join(
                native(argument, module) for argument in split_fields(callback[1])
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
            # A record by its C++ name, an opaque type by its name, a scalar by its integer.
            name = written.split("::")[-1]
            opaque_name = name in opaque and not scalars.qualified_scalar(
                module, written
            )
            target = scalars.record(module, written, pointer_names) or (
                name if opaque_name else native(written, module)
            )
            return f"{'const ' if pointer[1] == 'const' else ''}{target} *"
        record = scalars.record(module, rust, names)
        if record is not None:
            return record
        rust = scalars.resolve(module, rust).split("::")[-1]
        if rust not in PRIMITIVES:
            raise ValueError(f"unsupported record field type: {rust}")
        return PRIMITIVES[rust]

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
            if cpp_type.endswith(" *") and target in pointer_names.values():
                tag = "struct"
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


def generate(root: Path = ROOT) -> dict[str, str]:
    """Fragments live only in the build directory; no generated inventory is checked in."""
    output: defaultdict[str, list[str]] = defaultdict(list)
    headers: dict[str, tuple[str, str]] = {}
    aliases: dict[str, str] = {}
    for header in sorted((root / "src/rust").glob("*.h*")):
        source = header.read_text(encoding="utf-8")
        text = re.sub(r"//[^\n]*|/\*.*?\*/", "", source, flags=re.S)
        aliases.update(re.findall(r"using\s+(\w+)\s*=\s*([^;]+);", text))
        for tag, body, alias in re.findall(
            r"(?:typedef\s+)?struct\s*(\w+)?\s*\{([^{}]*)\}\s*(\w+)?\s*;", text, re.S
        ):
            headers[alias or tag] = (header.name, body)
    masked = masked_rust_sources(root)
    # Sorted by C++ name, so the output does not depend on the hosting module.
    records = sorted(declarations(root, masked))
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
        header, body = headers.get(aliases.get(name, name).split("<")[0], ("", ""))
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
    shared: defaultdict[str, list[SharedRecord]] = defaultdict(list)
    sources = [(path, uncommented) for path, uncommented, _ in masked]
    texts = [
        pair
        for path, uncommented, code in masked
        for pair in module_texts(uncommented, module_path(path, root), code)
    ]
    for record in shared_records(
        root, sources=sources, declared=records, module_entries=texts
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
    # Layout types need their declaring headers; component fragments add their own.
    output["abi-includes.inc"] = sorted(
        [
            f'#include "rust/{headers[name][0]}"'
            for name, *_ in records
            if name in headers
        ]
        + [f'#include "abi-record-{group}.h"' for group in shared]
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
