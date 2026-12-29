#!/usr/bin/env python3
"""Measure what the simulation suite notices, by planting faults in the Rust code.

A scenario is worth the wrong ports it would notice. `plant` rewrites a sample of
expressions of a scratch checkout so that each can go wrong in one way a port does:
a negated condition, a boundary off by one, a dropped operand, a constant off by one,
a statement left out. All sit in one build, and `OPENTTD_FAULT=<number>` switches one
on. `build` builds that tree. `reach` plays the healthy build and records which
scenario runs which site. `run` switches faults on, one per game, and records which
scenarios fail. `report` counts.

A fault that no scenario runs is a gap in what the suite plays; one that runs and is
not noticed is a gap in what it compares, or changes nothing (docs/rust-migration.md).
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import random
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from collections import Counter, defaultdict
from collections.abc import Collection, Iterator, Mapping, Sequence
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Literal, TypedDict
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

if TYPE_CHECKING:
    from rust_syntax import Node
    from simulation.game import Job
    from simulation.models import Executed, Plan, Run


VerdictKind = Literal["passed", "diff", "crash", "timeout", "harness_error"]
ALL_KINDS: frozenset[str] = frozenset(
    {"passed", "diff", "crash", "timeout", "harness_error"}
)
NOTICED_KINDS: frozenset[str] = frozenset({"diff", "crash"})
ERROR_KINDS: frozenset[str] = frozenset({"timeout", "harness_error"})
COMPARISON_EXCEPTIONS: frozenset[str] = frozenset(
    {"RuntimeError", "ValueError", "AssertionError"}
)
TIMEOUT_EXCEPTIONS: frozenset[str] = frozenset({"TimeoutExpired", "StepExpired"})
MODE_EXIT = re.compile(
    r"^(snapshots|plain):\s+(reference|candidate)\s+exited\s+with\s+(timeout|-?\d+)$"
)
HARNESS_EXC = re.compile(r"^harness error:\s*([A-Za-z_]\w*):\s*(.*)$", re.DOTALL)
REFERENCE_ERROR = re.compile(
    r"\breference\s*:"
    r"|\breference and candidate base graphics differ\b"
    r"|\b(?:the original|reference)\s+(?:did not|exits?|exited|made no|"
    r"printed nothing|failed|console evidence incomplete|profile evidence incomplete)\b"
)
CANDIDATE_CRASH_MSG = re.compile(r"\bcandidate\s+exits?\s+-?[1-9]\d*\b")
PAIRED_LIST_EXITS = re.compile(r"\bexits\s+\[(-?\d+|'timeout'),\s*(-?\d+|'timeout')\]")
PAIRED_AND_EXITS = re.compile(r"\bexits\s+(-?\d+)\s+and\s+(-?\d+)\b")
COMPARISON_DIFF_MSG = re.compile(
    r"\bdiffer(?:s|ed|ent)?\b"
    r"|\bthe games have another\b"
    r"|\bcandidate wrote no branch-witnesses\.json\b"
    r"|\blacks required branches\b"
    r"|\bthe candidate did not mix\b"
    r"|\bthe game changed [A-Z0-9_]+\b"
    r"|\bthe image is not of the whole map\b"
)
TIMEOUT_MSG = re.compile(r"\bno progress in \d+|\btimed out\b|\btimeout\b", re.I)


class Verdict(TypedDict):
    """What the harness said of one scenario."""

    scenario: str
    passed: bool
    kind: VerdictKind
    seconds: float
    differences: list[str]
    problems: list[str]


class Judged(Verdict):
    """A verdict on the game with one fault on."""

    fault: int


class PlayRecord(TypedDict):
    """Fields of a `reach.json` row read by `summarize` and `print_scenarios`."""

    passed: bool
    seconds: float
    sites: list[int]


ROOT = Path(__file__).resolve().parents[1]
# `planted.rs` sits in `openttd-core` so every game runtime crate shares one `STATE` and
# `REACHED` without circular dependencies or Cargo.toml edits. Omitted workspace crates:
# - `openttd-crypto`: does not depend on `openttd-core` (network crypto primitives).
# - `openttd-gui-input`: preloaded harness helper library, not game code.
# Also omitted: `rust/openttd-strgen/src/main.rs` (standalone build-time `strgen` CLI
# binary; the library modules ARE planted because `game_text.rs` calls them at runtime).
CRATES = {
    "openttd-core": "crate",
    "openttd-strgen": "openttd_core",
    "openttd-kernels": "openttd_core",
    "openttd-gui": "openttd_core",
}
MODULE = "rust/openttd-core/src/planted.rs"
LIB_FILE = "rust/openttd-core/src/lib.rs"
LIB_ANCHOR = "#![forbid(unsafe_code)]\n"
OMITTED_FILES = frozenset({"rust/openttd-strgen/src/main.rs"})
MANIFEST = "planted.json"
BUNDLE_BINARIES = (
    "candidate-runtime/openttd-rust",
    "reference-runtime/openttd",
)
# Optional `openttd-kernels` features enabled in Linux builds so `plant` checks them.
LINUX_FEATURES = (
    "native-assert",
    "freetype",
    "fontconfig",
    "harfbuzz",
    "icu-i18n",
    "sdl2",
    "opusfile",
    "curl",
    "liblzma",
    "lzo",
    "zlib",
)
# Code that no Linux game runs, that only tests/fixtures run, or whose only effect is a check.
SKIPPED_FILES = re.compile(
    r"(^|/)(tests?|testing|fixture|test_\w+|\w+_tests?|oracle|witness|services_assert|"
    r"planted|native_test_support|cachecheck|dbg_helpers|\w*win32\w*|\w*winhttp|"
    r"xaudio2_s|allegro_s|string_uniscribe|crashlog|abi|table|townname_data)(/|\.rs$)"
)
# Nodes whose expressions are constants, patterns, types or unparsed macro text.
CLOSED = {
    "const_item", "static_item", "macro_definition", "macro_invocation", "attribute_item",
    "inner_attribute_item", "foreign_mod_item", "enum_item", "struct_item", "union_item",
    "type_item", "array_type", "const_block", "match_pattern", "type_arguments",
    "where_clause", "token_tree", "use_declaration", "trait_item",
}  # fmt: skip
TEST_MODULES = frozenset({"test", "tests", "testing", "fixture"})
WITNESS_CALLEE = re.compile(
    r"^(?:(?:crate::)?(?:witness|w)::(?:hit|add|enabled)|(?:crate::)?ground::hit|hit)$"
)
# Known `#[cfg(...)]` predicates for a Linux x86-64 release production build.
CFG_KNOWN: dict[str, bool] = {
    "test": False,
    'feature="test-kit"': False,
    'feature="native-test-support"': False,
    'feature="native-debug"': False,
    "windows": False,
    "unix": True,
    'target_os="linux"': True,
    'target_os="windows"': False,
    'target_os="macos"': False,
    'target_env="msvc"': False,
    'target_env="gnu"': True,
    'target_pointer_width="32"': False,
    'target_pointer_width="64"': True,
    'target_arch="aarch64"': False,
    'target_arch="x86"': False,
    'target_arch="x86_64"': True,
    'target_endian="big"': False,
    'target_endian="little"': True,
    "openttd_dedicated": False,
}
BOUNDS = {b"<": "<=", b"<=": "<", b">": ">=", b">=": ">"}
LITERAL = re.compile(r"(\d[\d_]*|0x[0-9a-fA-F_]+)([iu](?:8|16|32|64|size))?$")
CFG_TOKEN = re.compile(r'[A-Za-z_][A-Za-z0-9_]*|"[^"]*"|[(),=]')
UNCOLLAPSIBLE_NODES = frozenset(
    {"line_comment", "string_literal", "raw_string_literal", "char_literal"}
)
FAULT_ENV_KEYS = frozenset({"OPENTTD_FAULT", "OPENTTD_FAULT_SITES"})
SCENARIO_INPUT_TREES = (
    "tools",
    "migration",
    "regression",
    "rust/openttd-gui-input",
    "rust/openttd-kernels/src/address/cases.txt",
)

# The statements that a fault leaves out.
LEFT_OUT = ("call_expression", "assignment_expression", "compound_assignment_expr")

RUNTIME = '''//! Written by `tools/planted_faults.py`: which planted fault is on, and which sites ran.
#![allow(unsafe_code, missing_docs, clippy::all, clippy::pedantic)]
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU8, AtomicU32, Ordering};
const UNREAD: u32 = u32::MAX;
const RECORDING: u32 = u32::MAX - 1;
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;
const MAP_FAILED: *mut c_void = !0usize as *mut c_void;
unsafe extern "C" {
    fn mmap(
        addr: *mut c_void,
        length: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: isize,
    ) -> *mut c_void;
}
static STATE: AtomicU32 = AtomicU32::new(UNREAD);
static REACHED: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
static INIT: OnceLock<u32> = OnceLock::new();
thread_local! {
    static IN_INIT: Cell<bool> = const { Cell::new(false) };
}
struct InitGuard;
impl Drop for InitGuard {
    fn drop(&mut self) {
        IN_INIT.with(|flag| flag.set(false));
    }
}
fn parse_fault(raw: &str) -> u32 {
    match raw.parse::<u32>() {
        Ok(id) if id != 0 && id != UNREAD && id != RECORDING && u64::from(id) < COUNT => id,
        _ => 0,
    }
}
/// Whether fault `id` is on.
#[inline]
pub fn on(id: u32) -> bool {
    let state = STATE.load(Ordering::Acquire);
    state != 0 && slow(id, state)
}
#[cold]
#[inline(never)]
fn slow(id: u32, mut state: u32) -> bool {
    if state == UNREAD {
        // What `read` calls may hold sites too, which must not re-enter `INIT`.
        if IN_INIT.with(Cell::get) {
            return false;
        }
        state = *INIT.get_or_init(|| {
            IN_INIT.with(|flag| flag.set(true));
            let _guard = InitGuard;
            let chosen = read();
            STATE.store(chosen, Ordering::Release);
            chosen
        });
    }
    if state == RECORDING {
        if u64::from(id) < COUNT {
            let map = REACHED.load(Ordering::Acquire);
            if !map.is_null() {
                unsafe { AtomicU8::from_ptr(map.add(id as usize)).store(1, Ordering::Relaxed) };
            }
        }
        return false;
    }
    state != 0 && state == id
}
fn read() -> u32 {
    if let Ok(path) = std::env::var("OPENTTD_FAULT_SITES") {
        use std::os::fd::AsRawFd;
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).unwrap();
        file.set_len(COUNT).unwrap();
        let map = unsafe {
            mmap(std::ptr::null_mut(), COUNT as usize, PROT_READ | PROT_WRITE, MAP_SHARED, file.as_raw_fd(), 0)
        };
        assert!(map != MAP_FAILED);
        REACHED.store(map.cast(), Ordering::Release);
        return RECORDING;
    }
    std::env::var("OPENTTD_FAULT").ok().map_or(0, |raw| parse_fault(&raw))
}
'''  # fmt: skip


@dataclass(frozen=True)
class Site:
    """One expression that can go wrong: bytes start..end of file become `text`."""

    file: str
    line: int
    function: str
    kind: str
    start: int
    end: int
    original: str
    text: str  # With @ON@ for the switch.


@dataclass(frozen=True)
class Summary:
    """Categorized verdicts for one `report` invocation."""

    reached: dict[int, set[str]]
    healthy: dict[str, PlayRecord]
    unhealthy: list[str]
    judged: set[int]
    noticed: set[int]
    diffs: set[int]
    crashes: set[int]
    missed: set[int]
    pending: set[int]
    errored: set[int]
    timeouts: set[int]
    harness_errors: set[int]


def raised(literal: str) -> str | None:
    """The literal one higher, or one lower where that would overflow its likely type."""
    match = LITERAL.match(literal)
    if match is None:
        return None
    value = int(match[1].replace("_", ""), 0)
    if value.bit_count() > 1 and (value + 1).bit_count() == 1 and value > 8:
        return f"{value - 1}{match[2] or ''}"
    return f"{value + 1}{match[2] or ''}"


def has_uncollapsible_multiline(node: "Node") -> bool:
    """Whether collapsing newlines inside `node` could alter Rust syntax or literals."""
    stack = [node]
    while stack:
        current = stack.pop()
        if current.type == "line_comment":
            return True
        if current.type in UNCOLLAPSIBLE_NODES and b"\n" in current.text:
            return True
        stack.extend(current.children)
    return False


def collapse_operand(node: "Node", text: str) -> str | None:
    """Collapse newlines in a duplicated operand, or return None if unsafe."""
    if "\n" not in text:
        return text
    if has_uncollapsible_multiline(node):
        return None
    return re.sub(r"\s*\n\s*", " ", text)


def operator_site(
    left: "Node", operator: bytes, right: "Node", source: bytes
) -> tuple[str, str] | None:
    """(kind, replacement) for `left operator right`."""
    a = source[left.start_byte : left.end_byte].decode()
    b = source[right.start_byte : right.end_byte].decode()
    if operator in BOUNDS:
        flat_a = collapse_operand(left, a)
        flat_b = collapse_operand(right, b)
        if flat_a is None or flat_b is None:
            return None
        return "bound", (
            f"(if @ON@ {{ ({flat_a}) {BOUNDS[operator]} ({flat_b}) }}"
            f" else {{ ({flat_a}) {operator.decode()} ({flat_b}) }})"
        )
    if operator == b"&&":
        return "operand", f"(({a}) && (@ON@ || ({b})))"
    if operator == b"||":
        return "operand", f"(({a}) || (!@ON@ && ({b})))"
    return None


def constant_site(node: "Node", literal: str) -> tuple[str, str] | None:
    """A constant behind a reference lives as long as the program; a chosen one does not."""
    if not node.parent or node.parent.type not in ("binary_expression", "arguments"):
        return None
    if (wrong := raised(literal)) is None:
        return None
    return "constant", f"(if @ON@ {{ {wrong} }} else {{ {literal} }})"


def statement_site(node: "Node", statement: str) -> tuple[str, str] | None:
    if (
        node.named_children
        and statement.endswith(";")
        and node.named_children[0].type in LEFT_OUT
    ):
        return "statement", f"if !@ON@ {{ {statement} }}"
    return None


def expression_site(node: "Node", source: bytes) -> tuple[str, "Node", str] | None:
    """(kind, node, replacement) for the way this one node can go wrong."""

    def text(part: "Node") -> str:
        return source[part.start_byte : part.end_byte].decode()

    found = None
    if node.type == "if_expression":
        node = node.child_by_field_name("condition")
        if node.type not in ("let_condition", "let_chain"):
            found = "condition", f"(({text(node)}) != @ON@)"
    elif node.type == "binary_expression":
        left = node.child_by_field_name("left")
        right = node.child_by_field_name("right")
        operator = node.child_by_field_name("operator").text
        found = operator_site(left, operator, right, source)
    elif node.type == "integer_literal":
        found = constant_site(node, text(node))
    elif node.type == "expression_statement":
        found = statement_site(node, text(node))
    return found and (found[0], node, found[1])


def referenced(node: "Node") -> bool:
    """Whether a reference is taken to a value that this node is part of."""
    parent = node.parent
    while (
        parent is not None and "statement" not in parent.type and parent.type != "block"
    ):
        if parent.type == "reference_expression":
            return True
        parent = parent.parent
    return False


def attributes(node: "Node") -> list[str]:
    """The outer `#[...]` attributes written before an item (ignoring comments)."""
    found: list[str] = []
    previous = node.prev_named_sibling
    while previous is not None and previous.type in (
        "attribute_item",
        "line_comment",
        "block_comment",
    ):
        if previous.type == "attribute_item":
            found.append(previous.text.decode())
        previous = previous.prev_named_sibling
    return found


def _parse_cfg_list(tokens: list[str], index: int) -> tuple[list[bool | None], int]:
    values: list[bool | None] = []
    while index < len(tokens) and tokens[index] != ")":
        value, index = _parse_cfg_expr(tokens, index)
        values.append(value)
        if index < len(tokens) and tokens[index] == ",":
            index += 1
    return values, index + 1


def _combine_cfg(op: str, values: list[bool | None]) -> bool | None:
    if op == "not":
        return None if not values or values[0] is None else not values[0]
    if op == "all":
        if any(v is False for v in values):
            return False
        return True if all(v is True for v in values) else None
    if any(v is True for v in values):
        return True
    return False if all(v is False for v in values) else None


def _parse_cfg_expr(tokens: list[str], index: int) -> tuple[bool | None, int]:
    if index >= len(tokens):
        return None, index
    head = tokens[index]
    if (
        head in ("all", "any", "not")
        and index + 1 < len(tokens)
        and tokens[index + 1] == "("
    ):
        values, next_index = _parse_cfg_list(tokens, index + 2)
        return _combine_cfg(head, values), next_index
    if index + 2 < len(tokens) and tokens[index + 1] == "=":
        return CFG_KNOWN.get(f"{head}={tokens[index + 2]}"), index + 3
    return CFG_KNOWN.get(head), index + 1


def cfg_inactive(attr: str) -> bool:
    """Whether `attr` is `#[test]` or a `#[cfg(...)]` inactive on Linux production."""
    if re.match(r"^#\[\s*(?:[\w:]+::)?test\b", attr):
        return True
    match = re.match(r"^#\[\s*cfg\s*\((.*)\)\s*\]$", attr, re.DOTALL)
    if match is None:
        return False
    tokens = CFG_TOKEN.findall(match[1])
    value, _ = _parse_cfg_expr(tokens, 0)
    return value is False


def is_witness_call(node: "Node") -> bool:
    """Whether `call_expression` invokes a harness witness counter or helper."""
    callee = node.child_by_field_name("function")
    if callee.type == "field_expression":
        field = callee.child_by_field_name("field")
        return field.text.decode().startswith("witness_")
    return bool(WITNESS_CALLEE.match(callee.text.decode()))


def is_witness_node(node: "Node") -> bool:
    """Whether an AST node is pure witness-counter instrumentation."""
    if node.type == "call_expression":
        return is_witness_call(node)
    if node.type == "expression_statement" and node.named_children:
        first = node.named_children[0]
        return first.type == "call_expression" and is_witness_call(first)
    if node.type == "if_expression":
        condition = node.child_by_field_name("condition")
        return condition.type == "call_expression" and is_witness_call(condition)
    return False


def closed(node: "Node") -> bool:
    if node.type in CLOSED or is_witness_node(node):
        return True
    if any(cfg_inactive(attr) for attr in attributes(node)):
        return True
    if node.type == "mod_item":
        name = node.child_by_field_name("name").text.decode()
        return name in TEST_MODULES
    if node.type == "function_item":
        head = node.text.decode(errors="replace").split("{", 1)[0]
        name = node.child_by_field_name("name").text.decode()
        if name.startswith("witness_") or (name == "hit" and "Witness" in head):
            return True
        return bool(
            re.search(
                r'\bconst\s+(?:unsafe\s+)?(?:extern\s+(?:"[^"]*"\s+)?)?fn\b', head
            )
        )
    return False


def replaceable(kind: str, target: "Node", source: bytes) -> bool:
    """Whether the program still compiles with that node replaced."""
    if kind == "constant":
        return not referenced(target)
    if kind == "statement":
        # A variable declared without a value needs each of its assignments.
        statement = source[target.start_byte : target.end_byte]
        first = re.match(rb"(\w+) = ", statement)
        return not first or not re.search(
            rb"\blet " + first[1] + rb"(: [^=;]+)?;", source
        )
    return True


def file_sites(path: str, source: bytes, root: "Node") -> Iterator[Site]:
    stack = [(root, "")]
    while stack:
        node, function = stack.pop()
        if closed(node):
            continue
        if node.type == "function_item":
            function = node.child_by_field_name("name").text.decode()
        found = expression_site(node, source) if function else None
        if found and replaceable(found[0], found[1], source):
            kind, target, text = found
            yield Site(
                path,
                target.start_point[0] + 1,
                function,
                kind,
                target.start_byte,
                target.end_byte,
                source[target.start_byte : target.end_byte].decode(),
                text,
            )
        # An array's length is a constant; its elements are not reached by calls.
        children = node.named_children
        if node.type == "array_expression" and node.child_by_field_name("length"):
            children = children[:-1]
        stack += [(child, function) for child in children]


def all_sites(tree: Path) -> list[Site]:
    from rust_syntax import PARSER, parser_input

    found: list[Site] = []
    for crate in CRATES:
        base = tree / "rust" / crate / "src"
        for path in sorted(base.rglob("*.rs")):
            name = str(path.relative_to(tree))
            if name == MODULE or name in OMITTED_FILES:
                continue
            if SKIPPED_FILES.search(name.split("/src/", 1)[1]):
                continue
            source = git_text(tree, name)
            data = parser_input(source.decode())
            if len(data) != len(source):
                raise ValueError(f"{name}: the parser input moved")
            found += file_sites(name, source, PARSER.parse(data).root_node)
    return found


def disjoint(sites: list[Site], count: int, seed: int) -> list[Site]:
    """A uniform sample of sites, none inside another."""
    order = sites[:]
    random.Random(seed).shuffle(order)
    taken: dict[str, list[tuple[int, int]]] = defaultdict(list)
    chosen = []
    for site in order:
        if len(chosen) == count:
            break
        if all(site.end <= a or site.start >= b for a, b in taken[site.file]):
            taken[site.file].append((site.start, site.end))
            chosen.append(site)
    return chosen


def write(tree: Path, sites: list[Site], dropped: set[int]) -> None:
    """Rewrite each chosen file from its committed text; site N keeps the number N."""
    by_file: dict[str, list[tuple[int, Site]]] = defaultdict(list)
    for number, site in enumerate(sites, 1):
        if number not in dropped:
            by_file[site.file].append((number, site))
    for name in {site.file for site in sites}:
        source = git_text(tree, name)
        krate = CRATES[name.split("/")[1]]
        for number, site in sorted(by_file[name], key=lambda row: -row[1].start):
            text = site.text.replace("@ON@", f"{krate}::planted::on({number})")
            # The compiler names lines, so no replacement may move the ones after it.
            newline_diff = site.original.count("\n") - text.count("\n")
            if newline_diff < 0:
                raise ValueError(
                    f"{name}:{site.line}: replacement added {-newline_diff} newlines"
                )
            text += "\n" * newline_diff
            source = source[: site.start] + text.encode() + source[site.end :]
        path = tree / name
        if path.read_bytes() != source:
            path.write_bytes(source)
    (tree / MODULE).write_text(RUNTIME + f"const COUNT: u64 = {len(sites) + 1};\n")
    lib_text = git_text(tree, LIB_FILE).decode()
    if LIB_ANCHOR not in lib_text:
        raise RuntimeError(
            f"{LIB_FILE}: expected {LIB_ANCHOR!r} to inject `pub mod planted;`"
        )
    (tree / LIB_FILE).write_text(lib_text.replace(LIB_ANCHOR, "pub mod planted;\n", 1))


def git_text(tree: Path, name: str) -> bytes:
    return subprocess.run(
        ["git", "show", f"HEAD:{name}"], cwd=tree, capture_output=True, check=True
    ).stdout


def refused(tree: Path) -> list[tuple[str, int, int]]:
    """(file, first line, last line) of each compile error of the rewritten crates."""
    packages = [arg for crate in CRATES for arg in ("-p", crate)]
    features = ",".join(f"openttd-kernels/{feature}" for feature in LINUX_FEATURES)
    done = subprocess.run(
        [
            sys.executable,
            "tools/migration.py",
            "exec",
            "--",
            "cargo",
            "check",
            "--release",
            *packages,
            "--features",
            features,
            "--message-format=json",
        ],
        cwd=tree,
        capture_output=True,
        text=True,
        check=False,
    )
    found = []
    for line in done.stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line).get("message") or {}
        if isinstance(message, dict) and message.get("level") == "error":
            spans = message.get("spans", [])
            for child in message.get("children", []):
                spans = spans + child.get("spans", [])
            found += [(s["file_name"], s["line_start"], s["line_end"]) for s in spans]
    if done.returncode and not found:
        raise RuntimeError(done.stderr[-3000:])
    return found if done.returncode else []


def plant(args: argparse.Namespace) -> None:
    tree = args.tree.resolve()
    if subprocess.run(
        ["git", "diff", "--quiet", "HEAD", "--", "tools"], cwd=tree
    ).returncode:
        sys.exit(f"{tree} has changed tools; plant faults in a scratch checkout")
    # A file that an earlier planting changed and this one leaves alone must go back too.
    subprocess.run(
        ["git", "checkout", "-q", "HEAD", "--", "rust"], cwd=tree, check=True
    )
    (tree / MODULE).unlink(missing_ok=True)
    (tree / "rust/openttd-kernels/src/planted.rs").unlink(missing_ok=True)
    every = all_sites(tree)
    sites = disjoint(every, args.count, args.seed)
    print(
        f"{len(every)} sites, {len(sites)} chosen:",
        dict(Counter(s.kind for s in sites)),
    )
    dropped: set[int] = set()
    while True:
        write(tree, sites, dropped)
        errors = refused(tree)
        if not errors:
            break
        before = len(dropped)
        for number, site in enumerate(sites, 1):
            last = site.line + site.original.count("\n")
            if any(
                f == site.file and a <= last and b >= site.line for f, a, b in errors
            ):
                dropped.add(number)
        if len(dropped) == before:
            # An error can name a use far from its cause, such as a value never assigned.
            dropped |= {
                number
                for number, site in enumerate(sites, 1)
                if any(f == site.file and abs(a - site.line) < 80 for f, a, _ in errors)
            }
        print(f"{len(dropped)} sites do not compile", flush=True)
        if len(dropped) == before:
            sys.exit(f"compile errors outside every site: {errors[:5]}")
    record = {
        "commit": subprocess.run(["git", "rev-parse", "HEAD"], cwd=tree, capture_output=True,
                                 text=True, check=True).stdout.strip(),
        "seed": args.seed,
        "candidates": len(every),
        "sites": {n: asdict(s) for n, s in enumerate(sites, 1) if n not in dropped},
    }  # fmt: skip
    (tree / MANIFEST).write_text(json.dumps(record, indent=1) + "\n")
    print(f"{len(record['sites'])} faults planted; build the tree next")


EXPORT = """
import sys
from pathlib import Path
sys.path.insert(0, "tools")
import migration
from simulation import configuration, runtime
configuration.configure(configuration.Configuration(
    common_local=migration.COMMON_LOCAL, reference=migration.REFERENCE,
    reference_build=migration.REFERENCE_BUILD, candidate_build=migration.CANDIDATE_BUILD,
    sanitize=False, memcheck=False))
runtime.export(Path(sys.argv[1]), migration)
"""


def build(args: argparse.Namespace) -> None:
    """Build the planted tree and freeze both games with every console adapter."""
    tree = args.tree.resolve()
    bundle = tree / ".local/bundle"
    shutil.rmtree(bundle, ignore_errors=True)
    for command in (["tools/migration.py", "build"], ["-c", EXPORT, str(bundle)]):
        subprocess.run([sys.executable, *command], cwd=tree, check=True)
    # What each number means goes with the build, whatever is planted in the tree next.
    shutil.copy2(tree / MANIFEST, bundle / MANIFEST)
    # A planted build must still be the game while every fault is off.
    runtime = bundle / "candidate-runtime"
    with tempfile.TemporaryDirectory() as home:
        sites_file = Path(home) / "sites"
        command = [str(runtime / "openttd-rust"), "-x", "-c", f"{home}/openttd.cfg", "-g",
                   "-G", "1", "-snull", "-mnull", "-vnull:ticks=9000"]  # fmt: skip
        for extra in ({}, {"OPENTTD_FAULT_SITES": str(sites_file)}):
            env = {**os.environ, "HOME": home, **extra}
            subprocess.run(command, cwd=runtime, env=env, check=True)
        if not sites_file.is_file() or not any(sites_file.read_bytes()):
            raise RuntimeError(
                f"planted smoke check wrote no reached sites to {sites_file}"
            )
    print(f"Bundle: {bundle}")


def _diff_mode(item: str | Mapping[str, object]) -> str | None:
    snapshot = str(item.get("snapshot", "")) if isinstance(item, Mapping) else item
    prefix = snapshot.split("/", 1)[0]
    return prefix if prefix in ("snapshots", "plain") else None


def _has_completed_diff(
    differences: Sequence[str | Mapping[str, object]], incomplete: set[str]
) -> bool:
    if not differences:
        return False
    if not incomplete:
        return True
    return any(
        (mode := _diff_mode(d)) is not None and mode not in incomplete
        for d in differences
    )


def _mode_exits(problems: list[str]) -> tuple[set[str], set[str], set[str]]:
    """(timeout_modes, ref_crash_modes, cand_crash_modes) parsed from exit problems."""
    timeouts: set[str] = set()
    ref_crashes: set[str] = set()
    cand_crashes: set[str] = set()
    for problem in problems:
        if match := MODE_EXIT.match(problem):
            mode, role, code = match.groups()
            if code == "timeout":
                timeouts.add(mode)
            elif role == "reference":
                ref_crashes.add(mode)
            else:
                cand_crashes.add(mode)
    return timeouts, ref_crashes, cand_crashes


def _classify_paired_exits(msg: str) -> VerdictKind | None:
    """Classify paired `(reference, candidate)` exit reports, checking reference first."""
    if match := PAIRED_LIST_EXITS.search(msg):
        ref_raw, cand_raw = match.groups()
        if "'timeout'" in (ref_raw, cand_raw):
            return "timeout"
        return (
            "harness_error"
            if int(ref_raw) != 0
            else ("crash" if int(cand_raw) != 0 else None)
        )
    if match := PAIRED_AND_EXITS.search(msg):
        ref_code, cand_code = int(match[1]), int(match[2])
        if ref_code < 0:
            return "harness_error"
        if cand_code < 0 or (ref_code == 0 and cand_code != 0):
            return "crash"
        return "diff" if ref_code != cand_code else None
    return None


def _classify_comparison_msg(msg: str, *, all_prepare_ok: bool) -> VerdictKind:
    if TIMEOUT_MSG.search(msg):
        return "timeout"
    if REFERENCE_ERROR.search(msg):
        return "harness_error"
    if (paired := _classify_paired_exits(msg)) is not None:
        return paired
    if CANDIDATE_CRASH_MSG.search(msg):
        return "crash"
    if COMPARISON_DIFF_MSG.search(msg) or (
        all_prepare_ok and re.search(r"\bcandidate\s*:", msg)
    ):
        return "diff"
    return "harness_error"


def _classify_harness_exception(
    exc_type: str, msg: str, *, all_prepare_ok: bool = False
) -> VerdictKind:
    """Default-closed hook exception classifier: only positive comparisons detect."""
    if exc_type in TIMEOUT_EXCEPTIONS:
        return "timeout"
    if exc_type not in COMPARISON_EXCEPTIONS:
        return "harness_error"
    return _classify_comparison_msg(msg, all_prepare_ok=all_prepare_ok)


def _status_role(
    path: Path, out: Path, build: object, builds: Mapping[str, Path]
) -> str | None:
    for role in ("reference", "candidate"):
        if build == str(builds[role]):
            return role
    for part in reversed(path.relative_to(out).parts):
        if part in ("reference", "candidate"):
            return part
    return None


def prepare_exits(
    out: Path, builds: Mapping[str, Path]
) -> list[tuple[str, int | str | None]]:
    """Collect `(role, exit)` from prepare-phase `exit-status.json` files under `out`."""
    found: list[tuple[str, int | str | None]] = []
    if not out.is_dir():
        return found
    for status in sorted(out.rglob("exit-status.json")):
        if any(
            part in ("snapshots", "plain") for part in status.relative_to(out).parts
        ):
            continue
        try:
            data = json.loads(status.read_text())
        except (OSError, json.JSONDecodeError):
            continue
        role = _status_role(status.parent, out, data.get("build"), builds)
        if role is not None:
            found.append((role, data.get("exit")))
    return found


def _prepare_exit_verdict(
    prepare_runs: Sequence[tuple[str, int | str | None]],
) -> VerdictKind | None:
    if any(
        role == "reference" and code not in (0, None, "timeout")
        for role, code in prepare_runs
    ):
        return "harness_error"
    if any(code == "timeout" for _, code in prepare_runs):
        return "timeout"
    if any(
        role == "candidate" and code not in (0, None, "timeout")
        for role, code in prepare_runs
    ):
        return "crash"
    return None


def classify_verdict(
    passed: bool,
    differences: Sequence[str | Mapping[str, object]],
    problems: list[str],
    *,
    prepare_runs: Sequence[tuple[str, int | str | None]] = (),
) -> VerdictKind:
    """Distinguish real fault detections (diff/crash) from timeouts and harness errors.

    Structured mode exits and prepare-child exits take precedence over incomplete stream
    diffs and untyped hook exceptions, while preserving valid sibling-mode diffs.
    """
    if passed:
        return "passed"
    timeouts, ref_crashes, cand_crashes = _mode_exits(problems)
    incomplete = timeouts | ref_crashes | cand_crashes
    if _has_completed_diff(differences, incomplete):
        return "diff"
    if (cand_crashes - ref_crashes - timeouts) or any(
        "sanitizer report" in p for p in problems
    ):
        return "crash"
    all_prepare_ok = bool(prepare_runs) and all(code == 0 for _, code in prepare_runs)
    exc_kinds = [
        _classify_harness_exception(m[1], m[2], all_prepare_ok=all_prepare_ok)
        for p in problems
        if (m := HARNESS_EXC.match(p))
    ]
    prep = None if ref_crashes or timeouts else _prepare_exit_verdict(prepare_runs)
    if prep is not None:
        return prep
    if ref_crashes or "harness_error" in exc_kinds:
        verdict: VerdictKind = "harness_error"
    elif timeouts or "timeout" in exc_kinds:
        verdict = "timeout"
    else:
        verdict = "crash" if "crash" in exc_kinds else "diff"
    return verdict


class Suite:
    """The healthy original beside the planted candidate, in worker processes."""

    def __init__(self, bundle: Path, out: Path) -> None:
        from simulation import configuration, core

        import migration

        configuration.configure(
            configuration.Configuration(
                common_local=migration.COMMON_LOCAL,
                reference=migration.REFERENCE,
                reference_build=migration.REFERENCE_BUILD,
                candidate_build=migration.CANDIDATE_BUILD,
                sanitize=False,
                memcheck=False,
            )
        )
        self.core = core
        self.out = out
        self.environment = migration.environment()
        self.builds: dict[str, Path] = {
            role: bundle / f"{role}-runtime" for role in core.ROLES
        }
        self.binaries = {
            "reference": self.builds["reference"] / "openttd",
            "candidate": self.builds["candidate"] / "openttd-rust",
        }
        self.scenarios = {s["name"]: s for s in core.scenario_list(False)}
        self.shared = out / "shared"
        for module in core.scenario_modules():
            if hasattr(module, "AI_FOLDER"):
                for scenario in self.scenarios.values():
                    if module.uses_ai(scenario):
                        scenario["scenario_ai"] = str(ROOT / "tools" / module.AI_FOLDER)
        keep_originals(self.shared / "originals", self.builds["reference"])
        share_warmups(self.shared)

    def play(self, name: str, label: str, extra: dict[str, str], limit: int) -> Verdict:
        """The harness's verdict on one scenario, with `extra` in the environment."""
        from simulation import scenario_runner

        out = self.out / "games" / label / name
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        (out / "gui-input").symlink_to(self.shared / "gui-input")
        result = scenario_runner.run_scenario(
            self.scenarios[name], self.binaries, self.builds, out, 3, limit,
            {**self.environment, **extra},
        )  # fmt: skip
        prep_runs = prepare_exits(out, self.builds)
        shutil.rmtree(out, ignore_errors=True)
        differences = [
            f"{d['snapshot']}/{d['chunk']}/{d['field']}"
            if d["chunk"]
            else f"{d['snapshot']}/{d['field']}"
            for d in result["differences"][:3]
        ]
        problems = [p[:200] for p in result["problems"][:3]]
        passed = bool(result["passed"])
        return {
            "scenario": name,
            "passed": passed,
            "kind": classify_verdict(
                passed,
                result["differences"],
                result["problems"],
                prepare_runs=prep_runs,
            ),
            "seconds": result["seconds"],
            "differences": differences,
            "problems": problems,
        }


def share_warmups(shared: Path) -> None:
    """One folder of warm-up games for every scenario and process."""
    import dataclasses

    from simulation import core, game

    warm = game.Job.cached_reference

    def once(
        job: "Job",
        key: str,
        scenario: "Mapping[str, object]",
        *,
        desync: bool = True,
        executable: Path | None = None,
    ) -> "Run":
        with core.file_lock(shared / f"{key}.lock", label="warm-up game"):
            return warm(
                dataclasses.replace(job, out=shared),
                key,
                scenario,
                desync=desync,
                executable=executable,
            )

    mock.patch.object(game.Job, "cached_reference", once).start()


def _replace_prefix(data: bytes, prefix: bytes, token: bytes) -> bytes:
    """Replace `prefix` in `data` only at path-component boundaries."""
    return re.sub(re.escape(prefix) + rb"(?=$|/|[\s\"':;])", lambda _: token, data)


def _contains_prefix(data: bytes, prefix: bytes) -> bool:
    """Whether `data` references `prefix` at a path-component boundary."""
    return bool(re.search(re.escape(prefix) + rb"(?=$|/|[\s\"':;])", data))


def _label_prefix(folder: Path, games_path: Path) -> bytes | None:
    """The `games/<label>` parent of `folder`, if `folder` lies inside `games`."""
    try:
        rel = folder.relative_to(games_path)
    except ValueError:
        return None
    return str(games_path / rel.parts[0]).encode() if rel.parts else None


def _hash_command(
    digest: "hashlib._Hash",
    plan: "Plan",
    here: bytes,
    label: bytes | None,
    games: bytes,
) -> bool:
    folder = plan["dir"]
    digest.update(b"command\0")
    for word in plan["command"]:
        raw = _replace_prefix(word.encode(), here, b"@dir")
        path = Path(word)
        is_external_file = (
            path.is_file() and folder not in path.parents and path != folder
        )
        if label is not None and _contains_prefix(raw, label):
            if not is_external_file:
                return False
            raw = _replace_prefix(raw, label, b"@label")
        if _contains_prefix(raw, games):
            return False
        digest.update(raw + b"\0")
        if is_external_file:
            data = path.read_bytes()
            digest.update(b"file\0" + str(len(data)).encode() + b"\0" + data + b"\0")
    return True


def _hash_env(
    digest: "hashlib._Hash",
    env: "Mapping[str, str]",
    here: bytes,
    games: bytes,
    games_path: Path,
) -> bool:
    digest.update(b"env\0")
    for key, value in sorted(env.items()):
        if key in FAULT_ENV_KEYS or key.startswith("OPENTTD_FAULT"):
            continue
        norm = _replace_prefix(value.encode(), here, b"@dir")
        if _contains_prefix(norm, games):
            target = Path(value)
            resolved = target.resolve() if target.exists() else None
            if (
                resolved is not None
                and resolved.is_file()
                and resolved != games_path
                and games_path not in resolved.parents
            ):
                data = resolved.read_bytes()
                norm = str(resolved).encode()
                digest.update(
                    b"envfile\0" + str(len(data)).encode() + b"\0" + data + b"\0"
                )
            else:
                return False
        digest.update(key.encode() + b"\0" + norm + b"\0")
    return True


def _hash_folder(
    digest: "hashlib._Hash", folder: Path, here: bytes, games: bytes
) -> bool:
    digest.update(b"files\0")
    for path in sorted(folder.rglob("*")):
        st = path.lstat()
        if stat.S_ISDIR(st.st_mode):
            continue
        rel = str(path.relative_to(folder)).encode()
        if stat.S_ISLNK(st.st_mode):
            target = _replace_prefix(os.readlink(path).encode(), here, b"@dir")
            if _contains_prefix(target, games):
                return False
            digest.update(b"symlink\0" + rel + b"\0" + target + b"\0")
        elif stat.S_ISREG(st.st_mode):
            data = _replace_prefix(path.read_bytes(), here, b"@dir")
            if _contains_prefix(data, games):
                return False
            digest.update(
                b"file\0" + rel + b"\0" + str(len(data)).encode() + b"\0" + data + b"\0"
            )
        else:
            return False
    return True


def original_key(plan: "Plan", games: bytes | Path) -> str | None:
    """A digest of all that a game reads, or None where it may read/write unhashed
    paths under `games` outside its folder."""
    games_bytes = games if isinstance(games, bytes) else str(games).encode()
    games_path = Path(os.fsdecode(games_bytes))
    folder = plan["dir"]
    here = str(folder).encode()
    label = _label_prefix(folder, games_path)
    digest = hashlib.sha256()
    digest.update(b"build\0" + str(plan["build"]).encode() + b"\0")
    if not _hash_command(digest, plan, here, label, games_bytes):
        return None
    if not _hash_env(digest, plan.get("env", {}), here, games_bytes, games_path):
        return None
    if not _hash_folder(digest, folder, here, games_bytes):
        return None
    return digest.hexdigest()


def _ignore_non_regular(directory: str, names: list[str]) -> list[str]:
    """Skip sockets, FIFOs and device nodes when copying cached game folders."""
    ignored: list[str] = []
    for name in names:
        mode = os.lstat(os.path.join(directory, name)).st_mode
        if not (stat.S_ISREG(mode) or stat.S_ISDIR(mode) or stat.S_ISLNK(mode)):
            ignored.append(name)
    return ignored


def _copy_cached_file(src: str, dst: str) -> str:
    """Hardlink read-only cached files; copy writable ones so shared cache stays immutable."""
    st = os.lstat(src)
    if not stat.S_ISREG(st.st_mode):
        return dst
    if (st.st_mode & 0o222) == 0:
        try:
            os.link(src, dst)
            return dst
        except OSError:
            pass
    return str(shutil.copy2(src, dst))


def recall(entry: Path, plan: "Plan") -> "Executed":
    """Put a kept game in the folder of `plan`, as if it had run there."""
    folder = plan["dir"]
    record = json.loads((entry / "run.json").read_text())
    then, now = record["dir"].encode(), str(folder).encode()
    shutil.rmtree(folder)
    shutil.copytree(
        entry / "files",
        folder,
        copy_function=_copy_cached_file,
        symlinks=True,
        ignore=_ignore_non_regular,
    )
    for path in folder.rglob("*"):
        if (
            not path.is_symlink()
            and stat.S_ISREG(path.lstat().st_mode)
            and path.suffix not in (".sav", ".tar", ".png", ".bmp")
        ):
            data = path.read_bytes()
            rewritten = _replace_prefix(data, then, now)
            if rewritten != data:
                path.unlink()
                path.write_bytes(rewritten)
    return {**record, "dir": folder, "command": plan["command"], "instructions": None}


def keep(entry: Path, done: "Executed") -> None:
    staged = entry.with_name(f"{entry.name}.{os.getpid()}")
    shutil.rmtree(staged, ignore_errors=True)
    files_dir = staged / "files"
    shutil.copytree(done["dir"], files_dir, symlinks=True, ignore=_ignore_non_regular)
    for path in files_dir.rglob("*"):
        st = path.lstat()
        if stat.S_ISREG(st.st_mode):
            path.chmod(stat.S_IMODE(st.st_mode) & ~0o222)
    record = {"exit": 0, "seconds": done["seconds"], "dir": str(done["dir"])}
    (staged / "run.json").write_text(json.dumps(record))
    try:
        staged.rename(entry)
    except OSError:  # Another process kept the same game first.
        shutil.rmtree(staged)


def keep_originals(cache: Path, reference: Path) -> None:
    """Play each distinct game of the original once: no fault changes it."""
    from simulation import game

    execute = game.execute_game
    cache.mkdir(parents=True, exist_ok=True)
    games = str(cache.parents[1] / "games").encode()

    def kept(plan: "Plan") -> "Executed":
        if plan["build"] != reference or plan["native_threads"] or plan["isolate"]:
            return execute(plan)
        if (key := original_key(plan, games)) is None:
            return execute(plan)
        entry = cache / key
        if (entry / "run.json").is_file():
            return recall(entry, plan)
        done = execute(plan)
        if done["exit"] == 0:
            keep(entry, done)
        return done

    mock.patch.object(game, "execute_game", kept).start()


SUITE: Suite | None = None


def begin(bundle: Path, out: Path) -> None:
    global SUITE
    SUITE = Suite(bundle, out)


def play(name: str, label: str, extra: dict[str, str], limit: int) -> Verdict:
    assert SUITE is not None
    return SUITE.play(name, label, extra, limit)


def workers(args: argparse.Namespace) -> concurrent.futures.ProcessPoolExecutor:
    shared = args.out.resolve() / "shared"
    shared.mkdir(parents=True, exist_ok=True)
    if not (shared / "gui-input").is_dir():
        shutil.copytree(args.bundle / "gui-input", shared / "gui-input")
    return concurrent.futures.ProcessPoolExecutor(
        args.jobs,
        initializer=begin,
        initargs=(args.bundle.resolve(), args.out.resolve()),
    )


def names(selectors: list[str]) -> list[str]:
    from simulation import core

    every = [s["name"] for s in core.scenario_list(False)]
    return [
        n for n in every if not selectors or any(re.fullmatch(p, n) for p in selectors)
    ]


def comparison() -> str:
    """A digest of tracked non-doc files plus untracked scenario-input files.

    Tracked files catch every checked-in harness input (including port tables such as
    `rust/openttd-kernels/src/address/cases.txt`), while restricting untracked files to
    scenario input trees avoids invalidating resume over unrelated scratch files.
    """
    tracked = subprocess.run(
        ["git", "ls-files", "-z", "--", ".", ":!docs", ":!*.md"],
        cwd=ROOT,
        capture_output=True,
        check=True,
    ).stdout
    untracked = subprocess.run(
        [
            "git",
            "ls-files",
            "-oz",
            "--exclude-standard",
            "--",
            *SCENARIO_INPUT_TREES,
            ":!*.md",
        ],
        cwd=ROOT,
        capture_output=True,
        check=True,
    ).stdout
    digest = hashlib.sha256()
    for name in sorted(
        (set(tracked.split(b"\0")) | set(untracked.split(b"\0"))) - {b""}
    ):
        path = ROOT / os.fsdecode(name)
        if path.is_symlink():
            digest.update(name + b"\0link\0" + os.readlink(path).encode() + b"\0")
        elif path.is_file():
            digest.update(name + b"\0" + hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def expected_adapters() -> list[str]:
    from simulation import core

    return sorted(m.__name__.rsplit(".", 1)[1] for m in core.adapter_modules())


def _hash_binary(digest: "hashlib._Hash", root: Path, rel: str, label: str) -> None:
    binary = root / rel
    if not binary.is_file():
        sys.exit(f"{root} lacks required {label} {rel}")
    with binary.open("rb") as stream:
        file_hash = hashlib.file_digest(stream, "sha256").digest()
    digest.update(rel.encode() + b"\0" + file_hash)


def bundle_digest(bundle: Path) -> str:
    """Digest of the manifest, main binaries, GUI preload library, and every adapter."""
    manifest = bundle / MANIFEST
    if not manifest.is_file():
        sys.exit(f"{bundle} lacks {MANIFEST}")
    digest = hashlib.sha256()
    digest.update(b"manifest\0" + hashlib.sha256(manifest.read_bytes()).digest())
    for rel in BUNDLE_BINARIES:
        _hash_binary(digest, bundle, rel, "binary")
    _hash_binary(digest, bundle, "gui-input/libopenttd_gui_input.so", "library")
    adapters = expected_adapters()
    for role in ("candidate", "reference"):
        runtime = f"{role}-runtime"
        expected = {f"{runtime}/{kind}/openttd-{kind}" for kind in adapters}
        for rel in sorted(expected):
            _hash_binary(digest, bundle, rel, "adapter")
        extras = sorted(
            str(path.relative_to(bundle))
            for path in (bundle / runtime).glob("*/openttd-*")
            if path.is_file() and str(path.relative_to(bundle)) not in expected
        )
        for rel in extras:
            _hash_binary(digest, bundle, rel, "adapter")
    return digest.hexdigest()


def write_json_atomic(path: Path, data: object) -> None:
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(data) + "\n")
    tmp.replace(path)


def results(args: argparse.Namespace, *, create: bool = True) -> Path:
    """The folder of results, which belongs to one planting, bundle and state of the suite.
    Another planting or swapped binary gives the same numbers to other faults, and a
    changed scenario may notice what it passed before."""
    out = args.out.resolve()
    inputs = f"planting {bundle_digest(args.bundle)}\nsuite {comparison()}\n"
    stamp = out / "inputs"
    if create:
        if not stamp.is_file() and not any(out.glob("*.json*")):
            out.mkdir(parents=True, exist_ok=True)
            stamp.write_text(inputs)
    elif not out.is_dir() or not stamp.is_file():
        sys.exit(f"{out} has no planted-fault results ({stamp} missing)")
    if not stamp.is_file() or stamp.read_text() != inputs:
        sys.exit(
            f"{out} holds the results of another planting or suite; choose another folder"
        )
    return out


def reach(args: argparse.Namespace) -> None:
    """Play the healthy build once and persist which scenario runs which site."""
    out = results(args, create=True)
    (out / "sites").mkdir(parents=True, exist_ok=True)
    reach_path = out / "reach.json"
    known = json.loads(reach_path.read_text()) if reach_path.is_file() else {}
    selected = names(args.scenarios)
    rerun = bool(getattr(args, "rerun", False))
    todo = [n for n in selected if rerun or n not in known]
    if not todo:
        if not reach_path.is_file():
            write_json_atomic(reach_path, known)
        print(f"all {len(selected)} scenarios already recorded in {reach_path}")
        return
    with workers(args) as pool:
        futures = {}
        for name in todo:
            path = out / "sites" / name
            path.unlink(missing_ok=True)
            futures[
                pool.submit(
                    play, name, "reach", {"OPENTTD_FAULT_SITES": str(path)}, 1200
                )
            ] = path
        for future in concurrent.futures.as_completed(futures):
            result, path = future.result(), futures[future]
            data = path.read_bytes() if path.is_file() else b""
            sites = [n for n, flag in enumerate(data) if flag]
            entry = {**result, "sites": sites}
            old = known.get(result["scenario"])
            if old is not None and (
                old.get("passed") != entry["passed"]
                or set(old.get("sites", ())) != set(entry["sites"])
            ):
                (out / "verdicts.jsonl").unlink(missing_ok=True)
                (out / "selected.json").unlink(missing_ok=True)
            known[result["scenario"]] = entry
            write_json_atomic(reach_path, known)
            print(
                result["scenario"],
                "ok" if result["passed"] else "FAIL",
                result["seconds"],
                len(sites),
                *result["problems"],
                *result["differences"],
                flush=True,
            )


def _parse_verdict_row(line: str) -> tuple[int, str, VerdictKind] | None:
    try:
        row = json.loads(line)
    except json.JSONDecodeError:
        return None
    if not isinstance(row, dict) or not {"fault", "scenario", "passed"} <= row.keys():
        return None
    raw_kind = row.get("kind")
    kind: VerdictKind = (
        raw_kind
        if isinstance(raw_kind, str) and raw_kind in ALL_KINDS
        else classify_verdict(
            bool(row["passed"]),
            list(row.get("differences", ())),
            list(row.get("problems", ())),
        )
    )
    return int(row["fault"]), str(row["scenario"]), kind


def verdicts_in(log: Path) -> dict[int, dict[str, VerdictKind]]:
    """Fault -> scenario -> classified verdict kind (tolerating a truncated last line)."""
    done: dict[int, dict[str, VerdictKind]] = defaultdict(dict)
    if not log.is_file():
        return done
    lines = [
        (idx, text)
        for idx, text in enumerate(log.read_text().splitlines(), 1)
        if text.strip()
    ]
    for pos, (lineno, line) in enumerate(lines):
        parsed = _parse_verdict_row(line)
        if parsed is None:
            if pos == len(lines) - 1:
                print(
                    f"warning: ignoring truncated trailing line {lineno} in {log}",
                    file=sys.stderr,
                )
                break
            raise ValueError(f"{log}:{lineno}: malformed verdict line")
        fault, scenario, kind = parsed
        done[fault][scenario] = kind
    return done


def repair_truncated_jsonl(log: Path) -> None:
    """Trim a truncated trailing JSONL line before appending new verdicts."""
    if not log.is_file():
        return
    raw_lines = log.read_bytes().splitlines(keepends=True)
    while raw_lines and not raw_lines[-1].strip():
        raw_lines.pop()
    if not raw_lines:
        return
    last = raw_lines[-1].decode(errors="replace")
    if _parse_verdict_row(last) is None:
        print(
            f"warning: trimming truncated trailing line from {log}",
            file=sys.stderr,
        )
        raw_lines.pop()
        tmp = log.with_name(f".{log.name}.{os.getpid()}.tmp")
        tmp.write_bytes(b"".join(raw_lines))
        tmp.replace(log)
    elif not raw_lines[-1].endswith(b"\n"):
        with log.open("ab") as stream:
            stream.write(b"\n")


class Hunt:
    """Which scenario to play next for each fault."""

    def __init__(self, out: Path, scenarios: list[str], every: bool) -> None:
        self.reached = json.loads((out / "reach.json").read_text())
        self.every = every
        self.done = verdicts_in(out / "verdicts.jsonl")
        self.attempted: set[tuple[int, str]] = set()
        self.noticing = Counter(
            n
            for rows in self.done.values()
            for n, kind in rows.items()
            if kind in NOTICED_KINDS
        )
        self.runners: dict[int, list[str]] = defaultdict(list)
        for name in scenarios:
            if name in self.reached and self.reached[name]["passed"]:
                for site in self.reached[name]["sites"]:
                    self.runners[site].append(name)

    def worth(self, name: str) -> float:
        """How often a scenario noticed a fault, per second."""
        return (self.noticing[name] + 0.2) / (self.reached[name]["seconds"] + 1)

    def claim(self, fault: int) -> str | None:
        """The cheapest likely notice; retries prior inconclusive rows once per run."""
        rows = self.done[fault]
        if not self.every and any(kind in NOTICED_KINDS for kind in rows.values()):
            return None
        left = [
            n
            for n in self.runners[fault]
            if (fault, n) not in self.attempted
            and (n not in rows or rows[n] in ERROR_KINDS)
        ]
        if not left:
            return None
        name = max(left, key=self.worth)
        self.attempted.add((fault, name))
        return name

    def limit(self, name: str) -> int:
        return max(60, int(6 * self.reached[name]["seconds"]))

    def add(self, row: Judged) -> None:
        self.done[row["fault"]][row["scenario"]] = row["kind"]
        if row["kind"] in NOTICED_KINDS:
            self.noticing[row["scenario"]] += 1


def switch(args: argparse.Namespace) -> None:
    """Switch faults on one at a time and record what each scenario that runs one says."""
    out = results(args, create=False)
    verdicts_path = out / "verdicts.jsonl"
    repair_truncated_jsonl(verdicts_path)
    hunt = Hunt(out, names(args.scenarios), args.all)
    faults = (
        list(dict.fromkeys(args.faults))
        if args.faults
        else random.Random(args.seed).sample(
            sorted(hunt.runners), min(args.count, len(hunt.runners))
        )
    )
    selected_path = out / "selected.json"
    existing = json.loads(selected_path.read_text()) if selected_path.is_file() else []
    write_json_atomic(
        selected_path, list(dict.fromkeys([*(int(f) for f in existing), *faults]))
    )
    started = time.monotonic()
    with workers(args) as pool, verdicts_path.open("a") as stream:
        running: dict[concurrent.futures.Future[Verdict], int] = {}
        queue = list(faults)[::-1]
        while queue or running:
            while queue and len(running) < args.jobs + 2:
                fault = queue.pop()
                if (name := hunt.claim(fault)) is None:
                    continue
                switched = {"OPENTTD_FAULT": str(fault)}
                future = pool.submit(play, name, str(fault), switched, hunt.limit(name))
                running[future] = fault
                if args.all:
                    queue.append(fault)
            if not running:
                break
            finished, _ = concurrent.futures.wait(
                running, return_when=concurrent.futures.FIRST_COMPLETED
            )
            for future in finished:
                row: Judged = {"fault": running.pop(future), **future.result()}
                stream.write(json.dumps(row) + "\n")
                stream.flush()
                hunt.add(row)
                if not args.all:
                    queue.append(row["fault"])
    seen = sum(
        any(kind in NOTICED_KINDS for kind in hunt.done[f].values()) for f in faults
    )
    print(
        f"{seen} of {len(faults)} faults noticed in {time.monotonic() - started:.0f} s"
    )


# The first pattern that matches a file's path under `src/` names its area.
AREAS = (
    ("windows", r"openttd-gui/|\w*_gui\b|window|widget|dropdown|hotkeys|textbuf|querystring|autocompletion"),
    ("add-ons", r"newgrf|override_manager"),
    ("scripts", r"script|squirrel|\bai\b|ai_|\bgame(_config|_info|_scanner|_text)?\b"),
    ("network", r"network|tcp|udp|packet|admin|http|auth|crypto|survey|social"),
    ("saves", r"saveload|afterload|gamelog|\bsession\b"),
    ("drawing", r"blitter|gfx|font|sprite|bmp|png|screenshot|palette|viewport|ground\b|freetype|harfbuzz|icu|"
                r"texteff|landscape/|elrail"),
    ("files and devices", r"file|fio|ini|driver|sound|music|mixer|std|unix|thread|base_media|highscore|settings|"
                          r"console|strings|strgen|language|openttd\b|host|debug|currency|rev|tar_|json|heightmap|os_"),
)  # fmt: skip


def area(path: str) -> str:
    crate, name = path.removeprefix("rust/").split("/src/", 1)
    name = f"{crate}/{name}" if crate == "openttd-gui" else name
    return next(
        (title for title, pattern in AREAS if re.search(pattern, name)), "simulation"
    )


def _fault_outcome(
    runners: set[str], raw_rows: dict[str, VerdictKind], *, selected: bool = False
) -> tuple[str, set[VerdictKind]] | None:
    """Outcome bucket and observed kinds for one fault over its healthy runners."""
    if not runners:
        return None
    rows = {s: kind for s, kind in raw_rows.items() if s in runners}
    if not rows:
        return ("pending", set()) if selected else None
    kinds = set(rows.values())
    if "diff" in kinds:
        bucket = "diff"
    elif "crash" in kinds:
        bucket = "crash"
    elif not (runners <= rows.keys()):
        bucket = "pending"
    elif kinds == {"passed"}:
        bucket = "missed"
    else:
        bucket = "errored"
    return bucket, kinds


def summarize(
    plays: dict[str, PlayRecord],
    verdicts: dict[int, dict[str, VerdictKind]],
    *,
    selected: Collection[int] | None = None,
) -> Summary:
    """Partition attempted faults using only healthy scenarios from `reach.json`."""
    healthy = {n: row for n, row in plays.items() if row["passed"]}
    unhealthy = sorted(n for n, row in plays.items() if not row["passed"])
    reached: dict[int, set[str]] = defaultdict(set)
    for name, row in healthy.items():
        for site in row["sites"]:
            reached[int(site)].add(name)
    buckets: dict[str, set[int]] = {
        name: set()
        for name in (
            "diff",
            "crash",
            "missed",
            "pending",
            "errored",
            "timeout",
            "harness_error",
        )
    }
    selected_set = set(selected) if selected is not None else set()
    for fault in set(verdicts) | selected_set:
        outcome = _fault_outcome(
            reached.get(fault, set()),
            verdicts.get(fault, {}),
            selected=fault in selected_set,
        )
        if outcome is None:
            continue
        bucket, kinds = outcome
        buckets[bucket].add(fault)
        if bucket == "errored":
            for err_kind in ("timeout", "harness_error"):
                if err_kind in kinds:
                    buckets[err_kind].add(fault)
    noticed = buckets["diff"] | buckets["crash"]
    return Summary(
        reached=reached,
        healthy=healthy,
        unhealthy=unhealthy,
        judged=noticed | buckets["missed"],
        noticed=noticed,
        diffs=buckets["diff"],
        crashes=buckets["crash"],
        missed=buckets["missed"],
        pending=buckets["pending"],
        errored=buckets["errored"],
        timeouts=buckets["timeout"],
        harness_errors=buckets["harness_error"],
    )


def report(args: argparse.Namespace) -> None:
    """Print what the suite reaches and notices, by area, and what each scenario adds."""
    out = results(args, create=False)
    sites = {
        int(n): Site(**row)
        for n, row in json.loads((args.bundle / MANIFEST).read_text())["sites"].items()
    }
    plays = json.loads((out / "reach.json").read_text())
    verdicts = verdicts_in(out / "verdicts.jsonl")
    selected_path = out / "selected.json"
    selected = (
        [int(f) for f in json.loads(selected_path.read_text())]
        if selected_path.is_file()
        else None
    )
    summary = summarize(plays, verdicts, selected=selected)
    print_areas(sites, summary.reached.keys(), summary.judged, summary.noticed)
    print_breakdown(summary)
    print_scenarios(summary.healthy, summary.reached, args.top, summary.unhealthy)
    if args.missed:
        for number in sorted(summary.missed):
            site = sites[number]
            print(
                f"{number} {site.file}:{site.line} {site.function} {site.kind}: {' '.join(site.original.split())[:110]}"
            )


def print_breakdown(summary: Summary) -> None:
    """Print notice causes, errors, and partial-run survivorship-bias bounds."""
    print(
        f"\nverdicts: {len(summary.diffs)} diff, {len(summary.crashes)} crash, "
        f"{len(summary.missed)} missed, {len(summary.timeouts)} timeout, "
        f"{len(summary.harness_errors)} harness_error, {len(summary.pending)} pending"
    )
    unfinished = len(summary.pending) + len(summary.errored)
    total = len(summary.judged) + unfinished
    if unfinished and total:
        low = 100 * len(summary.noticed) / total
        high = 100 * (len(summary.noticed) + unfinished) / total
        print(
            f"note: partial/errored run ({len(summary.pending)} pending, "
            f"{len(summary.errored)} errored); noticed/judged has survivorship bias "
            f"(noticed faults finish sooner than missed ones). "
            f"Unbiased bounds over {total} attempted faults: {low:.0f}%..{high:.0f}%."
        )


def print_areas(
    sites: dict[int, Site],
    reached: Collection[int],
    judged: set[int],
    noticed: set[int],
) -> None:
    table = defaultdict(Counter)
    for number, site in sites.items():
        for title in (area(site.file), "all"):
            row = table[title]
            row["sites"] += 1
            row["reached"] += number in reached
            row["judged"] += number in judged
            row["noticed"] += number in noticed
    print(f"{'area':<20}{'sites':>7}{'reached':>9}{'judged':>8}{'noticed':>9}")
    for title, row in sorted(table.items(), key=lambda item: -item[1]["sites"]):
        share = f"{100 * row['noticed'] / row['judged']:.0f}%" if row["judged"] else "-"
        print(
            f"{title:<20}{row['sites']:>7}{100 * row['reached'] / row['sites']:>8.0f}%{row['judged']:>8}{share:>9}"
        )


def print_scenarios(
    healthy: dict[str, PlayRecord],
    reached: dict[int, set[str]],
    top: int,
    unhealthy: list[str] | None = None,
) -> None:
    only = Counter(next(iter(names)) for names in reached.values() if len(names) == 1)
    total_seconds = sum(p["seconds"] for p in healthy.values())
    print(
        f"\n{total_seconds:.0f} s in {len(healthy)} healthy scenarios; sites that one alone reaches:"
    )
    for name, count in only.most_common(top):
        print(f"{count:>5}  {healthy[name]['seconds']:>6.1f} s  {name}")
    idle = [n for n in healthy if n not in only]
    idle_seconds = sum(healthy[n]["seconds"] for n in idle)
    print(f"{len(idle)} healthy scenarios reach no site alone ({idle_seconds:.0f} s)")
    if unhealthy:
        print(
            f"excluded {len(unhealthy)} unhealthy scenarios from reach/report: "
            + ", ".join(unhealthy[:10])
        )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    planting = commands.add_parser("plant")
    planting.add_argument("tree", type=Path, help="scratch checkout to rewrite")
    planting.add_argument("--count", type=int, default=3000)
    planting.add_argument("--seed", type=int, default=1)
    planting.set_defaults(run=plant)
    building = commands.add_parser("build")
    building.add_argument("tree", type=Path)
    building.set_defaults(run=build)
    for name, action in (("reach", reach), ("run", switch)):
        command = commands.add_parser(name)
        command.add_argument(
            "scenarios", nargs="*", help="names, as whole regular expressions"
        )
        command.add_argument(
            "--bundle",
            type=Path,
            required=True,
            help="the planted build's runtime bundle",
        )
        command.add_argument("--out", type=Path, required=True)
        command.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
        if name == "reach":
            command.add_argument(
                "--rerun",
                action="store_true",
                help="re-run scenarios already recorded in reach.json",
            )
        if name == "run":
            command.add_argument("--count", type=int, default=400)
            command.add_argument("--seed", type=int, default=1)
            command.add_argument("--faults", type=int, nargs="*")
            command.add_argument(
                "--all",
                action="store_true",
                help="play every scenario that runs a fault, noticed or not",
            )
        command.set_defaults(run=action)
    reporting = commands.add_parser("report")
    reporting.add_argument("--bundle", type=Path, required=True)
    reporting.add_argument("--out", type=Path, required=True)
    reporting.add_argument("--top", type=int, default=40)
    reporting.add_argument(
        "--missed", action="store_true", help="list the faults that nothing noticed"
    )
    reporting.set_defaults(run=report)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
