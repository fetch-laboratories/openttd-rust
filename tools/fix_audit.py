#!/usr/bin/env python3
"""Pre-recheck fix-commit auditor (#1729).

Inspects the non-merge commits named for a re-check and reports:
1. Hard mechanical blockers (exit 1; must be fixed before starting a re-check):
   - `safe_assume_init`: safe fn taking `MaybeUninit` and calling `assume_init*`
   - `safe_closure_unsafe`: non-private safe fn lending an `unsafe`-derived
     reference to an arbitrary closure without a runtime borrow/lock guard
   - `safe_closure_in_unsafe`: safe fn invoking a caller closure inside an
     `unsafe` borrow block (`with_*` / `for_each_*`)
   - `safe_unbounded_lifetime`: non-private safe fn returning `&'a ...` with a
     caller-chosen lifetime from an `unsafe` block
   - `clone_from_derived_heap`: non-test `.clone_from(` in a file holding a
     `Vec<T>` where `T` derives `Clone` over heap-allocating fields
   - `allow_unsafe_code`: `#[allow(unsafe_code)]` / `#![allow(unsafe_code)]`
2. Concise `file:line` risk sites added in non-test lines of those fix commits
   (existing `rust/` symbol-name collisions, new helpers/constants, new
   allocations/clones, new runtime assertions, changed `unsafe` blocks) plus
   the Stage-1 Major checklist when supplied.

Runs as its own process when imported parsers need `uv run`.
"""

from __future__ import annotations

import argparse
import importlib
import json
import os
import re
import subprocess
import sys
from collections.abc import Iterator
from dataclasses import asdict, dataclass
from pathlib import Path, PurePosixPath
from typing import Any, Protocol

try:
    tree_sitter = importlib.import_module("tree_sitter")
    tree_sitter_rust = importlib.import_module("tree_sitter_rust")
except ImportError:
    os.execvp(
        "uv",
        [
            "uv",
            "run",
            "--no-project",
            "--with",
            "tree-sitter==0.25.2",
            "--with",
            "tree-sitter-rust==0.24.0",
            "python3",
            *sys.argv,
        ],
    )


class Node(Protocol):
    type: str
    start_byte: int
    end_byte: int
    children: list["Node"]
    prev_named_sibling: "Node | None"
    parent: "Node | None"

    @property
    def start_point(self) -> tuple[int, int]: ...

    @property
    def end_point(self) -> tuple[int, int]: ...


RUST_PARSER = tree_sitter.Parser(tree_sitter.Language(tree_sitter_rust.language()))

HEAP_TYPES = re.compile(
    r"\b(?:String|Vec|NativeVec|Box|OsString|PathBuf|HashMap|BTreeMap|HashSet|BTreeSet)\b"
)
DERIVE_CLONE_STRUCT = re.compile(
    r"#\[derive\([^\]]*\bClone\b[^\]]*\)\]"
    r"(?:(?:\s*#\[[^\]]*\]|\s*///[^\n]*)*)"
    r"[^\{;]{0,160}\bstruct\s+([A-Z][A-Za-z0-9_]*)[^{;]*\{([^}]*)\}",
    re.S,
)
MANUAL_CLONE_IMPL = re.compile(r"\bimpl\s+Clone\s+for\s+([A-Z][A-Za-z0-9_]*)")
UNSAFE_REF_EXPR = re.compile(
    r"&\s*(?:mut\s+)?[\*\(]|\.(?:bytes|as_slice|as_ref|as_mut)\s*\("
    r"|from_raw_parts|get_unchecked"
)
RUNTIME_GUARD = re.compile(r"Guard::enter|\.lock\s*\(|\.borrow(?:_mut)?\s*\(")
ALLOW_UNSAFE = re.compile(r"#!?\s*\[\s*allow\s*\([^)]*\bunsafe_code\b")
ASSUME_INIT_CALL = re.compile(r"\bassume_init(?:_ref|_mut|_read)?\s*\(")
CLOSURE_REF_PARAM = re.compile(r"\bFn(?:Once|Mut)?\s*\([^)]*&")
RET_LIFETIME = re.compile(r"&\s*'([a-z_][a-z0-9_]*)\b")
ANY_LIFETIME = re.compile(r"'([a-z_][a-z0-9_]*)\b")
SERVICES_RET = re.compile(r"\b\w*(?:Services|Leaves)\b")
ALLOC_SITE = re.compile(
    r"\.(?:clone|cloned|to_vec|to_owned|clone_from)\s*\("
    r"|Vec::(?:new|with_capacity)\s*\("
)
CPP_ALLOC_SITE = re.compile(
    r"\bstd::(?:vector|string)\b|\.(?:push_back|emplace_back)\s*\("
)
ASSERT_SITE = re.compile(
    r"\b(?:native_assert|native_check|debug_assert|assert(?:_eq|_ne)?)\s*!"
)
UNSAFE_SITE = re.compile(
    r"\bunsafe\s*(?:\{|fn\b)|\bassume_init|#\[\s*expect\s*\(\s*unsafe_code"
)
FN_DECL = re.compile(
    r"^(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:unsafe\s+)?fn\s+([a-z_][a-z0-9_]*)\b"
)
CONST_DECL = re.compile(
    r"^(?:pub(?:\([^)]*\))?\s+)?const\s+([A-Z][A-Z0-9_]{3,})\s*:[^=]+=\s*(.+)"
)
HEX_LITERAL = re.compile(r"0x[0-9a-fA-F_]{4,}")
TEST_ATTR = re.compile(r"cfg\s*\(\s*test\s*\)|#\[\s*test\s*\]")

GENERIC_NAMES = frozenset(
    {
        "new",
        "default",
        "from",
        "into",
        "drop",
        "fmt",
        "clone",
        "clone_from",
        "eq",
        "ne",
        "cmp",
        "partial_cmp",
        "hash",
        "as_ref",
        "as_mut",
        "deref",
        "deref_mut",
        "main",
        "get",
        "set",
        "len",
        "is_empty",
        "clear",
        "reset",
        "init",
        "draw",
        "paint",
        "update",
        "close",
        "open",
        "start",
        "stop",
        "run",
        "read",
        "write",
        "push",
        "pop",
        "iter",
        "next",
        "index",
        "base",
        "from_base",
        "to_underlying",
        "from_underlying",
        "as_ptr",
        "as_const",
        "as_mut_ptr",
        "none",
        "enter",
        "on_click",
        "on_paint",
        "on_resize",
        "on_invalidate_data",
        "on_key_press",
        "on_dropdown_select",
        "on_query_text_finished",
        "on_realtime_tick",
        "on_game_loop",
        "draw_widget",
        "update_widget_size",
        "get_string",
        "get_widget_string",
        "set_string_parameters",
    }
)


@dataclass(frozen=True)
class Blocker:
    kind: str
    path: str
    line: int
    end_line: int
    name: str
    detail: str


@dataclass(frozen=True)
class RiskSite:
    path: str
    line: int
    text: str


@dataclass(frozen=True)
class WorkspaceSymbols:
    derived_heap: set[str]
    fn_index: dict[str, list[str]]
    const_index: dict[str, list[str]]


@dataclass(frozen=True)
class AuditResult:
    commits: list[str]
    non_merge_commits: list[str]
    head: str
    non_test_added_lines: int
    blockers: list[Blocker]
    dup_symbols: list[RiskSite]
    new_helpers: list[RiskSite]
    allocations: list[RiskSite]
    assertions: list[RiskSite]
    unsafe_sites: list[RiskSite]
    stage1_majors: list[str]

    @property
    def needs_audit(self) -> bool:
        return bool(
            self.blockers
            or self.dup_symbols
            or self.allocations
            or self.assertions
            or self.unsafe_sites
            or self.new_helpers
            or self.non_test_added_lines >= 30
        )


def walk(node: Node) -> Iterator[Node]:
    yield node
    for child in node.children:
        yield from walk(child)


def is_test_path(path: str) -> bool:
    name = PurePosixPath(path).name
    return (
        "/tests/" in path
        or path.endswith("/tests.rs")
        or name.startswith("test_")
        or "evidence_tests" in name
    )


def is_rust_crate_file(path: str) -> bool:
    parts = PurePosixPath(path).parts
    return (
        len(parts) >= 4
        and parts[0] == "rust"
        and parts[2] == "src"
        and path.endswith(".rs")
    )


def git_run(args: list[str], cwd: Path) -> str:
    return subprocess.check_output(["git", *args], cwd=cwd, text=True)


def git_show_bytes(rev: str, path: str, cwd: Path) -> bytes | None:
    proc = subprocess.run(
        ["git", "show", f"{rev}:{path}"],
        cwd=cwd,
        capture_output=True,
        check=False,
    )
    return proc.stdout if proc.returncode == 0 else None


def _read_git_blobs(
    rev: str, paths: list[str], cwd: Path
) -> Iterator[tuple[str, bytes]]:
    proc = subprocess.run(
        ["git", "cat-file", "--batch"],
        cwd=cwd,
        input="".join(f"{rev}:{p}\n" for p in paths).encode(),
        capture_output=True,
        check=True,
    )
    out = proc.stdout
    pos = 0
    for path in paths:
        nl = out.index(b"\n", pos)
        parts = out[pos:nl].decode().split()
        pos = nl + 1
        if len(parts) < 3 or parts[1] == "missing":
            continue
        size = int(parts[2])
        yield path, out[pos : pos + size]
        pos += size + 1


def _transitive_derived_heap(
    struct_defs: dict[str, str], manual_clone: set[str]
) -> set[str]:
    derived_heap: set[str] = set()
    changed = True
    while changed:
        changed = False
        for sname, body in struct_defs.items():
            if sname in derived_heap or sname in manual_clone:
                continue
            if HEAP_TYPES.search(body) or any(
                re.search(rf"\b{re.escape(h)}\b", body) for h in derived_heap
            ):
                derived_heap.add(sname)
                changed = True
    return derived_heap


@dataclass
class _IndexBuilder:
    fn_index: dict[str, list[str]]
    const_index: dict[str, list[str]]
    struct_defs: dict[str, str]
    manual_clone: set[str]


def _index_production_file(path: str, prod: str, builder: _IndexBuilder) -> None:
    for i, line in enumerate(prod.splitlines(), 1):
        stripped = line.strip()
        if m := FN_DECL.match(stripped):
            name = m.group(1)
            if name not in GENERIC_NAMES:
                builder.fn_index.setdefault(name, []).append(f"{path}:{i}")
        elif mc := CONST_DECL.match(stripped):
            builder.const_index.setdefault(mc.group(1), []).append(f"{path}:{i}")
    if "Clone" in prod and "struct " in prod:
        for m in DERIVE_CLONE_STRUCT.finditer(prod):
            builder.struct_defs[m.group(1)] = m.group(2)
    if "impl Clone for" in prod:
        for m in MANUAL_CLONE_IMPL.finditer(prod):
            builder.manual_clone.add(m.group(1))


def workspace_index(rev: str, cwd: Path) -> WorkspaceSymbols:
    """Scan non-test `rust/` files at `rev` once via `git cat-file --batch`."""
    files = git_run(
        ["ls-tree", "-r", "--name-only", rev, "--", "rust/"], cwd
    ).splitlines()
    rs_files = [f for f in files if is_rust_crate_file(f) and not is_test_path(f)]
    if not rs_files:
        return WorkspaceSymbols(set(), {}, {})
    builder = _IndexBuilder({}, {}, {}, set())
    for path, blob in _read_git_blobs(rev, rs_files, cwd):
        txt = blob.decode("utf-8", errors="replace")
        cfg_pos = txt.find("#[cfg(test)]")
        prod = txt[:cfg_pos] if cfg_pos >= 0 else txt
        _index_production_file(path, prod, builder)
    return WorkspaceSymbols(
        _transitive_derived_heap(builder.struct_defs, builder.manual_clone),
        builder.fn_index,
        builder.const_index,
    )


def test_line_ranges(data: bytes) -> list[tuple[int, int]]:
    tree = RUST_PARSER.parse(data)
    ranges: list[tuple[int, int]] = []
    for node in walk(tree.root_node):
        if node.type in ("mod_item", "function_item", "impl_item"):
            prev = node.prev_named_sibling
            while prev is not None and prev.type == "attribute_item":
                attr = data[prev.start_byte : prev.end_byte].decode(
                    "utf-8", errors="replace"
                )
                if TEST_ATTR.search(attr):
                    ranges.append((node.start_point[0] + 1, node.end_point[0] + 1))
                    break
                prev = prev.prev_named_sibling
    return ranges


def in_ranges(line: int, ranges: list[tuple[int, int]]) -> bool:
    return any(lo <= line <= hi for lo, hi in ranges)


def enclosing_impl_lifetimes(node: Node, data: bytes) -> set[str]:
    found: set[str] = set()
    cur = node.parent
    while cur is not None:
        if cur.type == "impl_item":
            for child in cur.children:
                if child.type == "declaration_list":
                    header = data[cur.start_byte : child.start_byte].decode(
                        "utf-8", errors="replace"
                    )
                    found.update(ANY_LIFETIME.findall(header))
                    break
        cur = cur.parent
    return found


def _body_has_unguarded_unsafe_ref(body: Node, data: bytes) -> bool:
    body_txt = data[body.start_byte : body.end_byte].decode("utf-8", errors="replace")
    if RUNTIME_GUARD.search(body_txt):
        return False
    return any(
        sub.type == "unsafe_block"
        and UNSAFE_REF_EXPR.search(
            data[sub.start_byte : sub.end_byte].decode("utf-8", errors="replace")
        )
        for sub in walk(body)
    )


def _closure_param_names(params: Node, data: bytes) -> list[str]:
    names: list[str] = []
    for child in params.children:
        if child.type != "parameter":
            continue
        ptxt = data[child.start_byte : child.end_byte].decode("utf-8", errors="replace")
        if re.search(r"\bFn(?:Once|Mut)?\s*\(", ptxt):
            if m := re.match(r"^(?:mut\s+)?([a-z_][a-z0-9_]*)\s*:", ptxt.strip()):
                names.append(m.group(1))
    return names


@dataclass(frozen=True)
class _FnParts:
    vis: str | None
    is_unsafe: bool
    name: str
    params: Node | None
    body: Node | None


def _parse_fn_parts(node: Node, data: bytes) -> _FnParts:
    vis: str | None = None
    is_unsafe = False
    name = ""
    params: Node | None = None
    body: Node | None = None
    for child in node.children:
        if child.type == "visibility_modifier":
            vis = data[child.start_byte : child.end_byte].decode()
        elif child.type == "function_modifiers":
            if "unsafe" in data[child.start_byte : child.end_byte].decode():
                is_unsafe = True
        elif child.type == "identifier":
            name = data[child.start_byte : child.end_byte].decode()
        elif child.type == "parameters":
            params = child
        elif child.type == "block":
            body = child
    return _FnParts(vis, is_unsafe, name, params, body)


def _unsafe_ref_helpers(root: Node, data: bytes) -> set[str]:
    helpers: set[str] = set()
    for node in walk(root):
        if node.type != "function_item":
            continue
        parts = _parse_fn_parts(node, data)
        if (
            parts.name
            and parts.body is not None
            and _body_has_unguarded_unsafe_ref(parts.body, data)
        ):
            helpers.add(parts.name)
    return helpers


@dataclass(frozen=True)
class _FileCtx:
    data: bytes
    path: str
    helpers: set[str]


def _check_safe_fn_blockers(
    node: Node, parts: _FnParts, ctx: _FileCtx, in_test: bool
) -> list[Blocker]:
    if parts.is_unsafe or parts.body is None or parts.params is None:
        return []
    data, path = ctx.data, ctx.path
    out: list[Blocker] = []
    line = node.start_point[0] + 1
    end_line = node.end_point[0] + 1
    sig = data[node.start_byte : parts.body.start_byte].decode(
        "utf-8", errors="replace"
    )
    body_txt = data[parts.body.start_byte : parts.body.end_byte].decode(
        "utf-8", errors="replace"
    )
    if "MaybeUninit" in sig and ASSUME_INIT_CALL.search(body_txt):
        out.append(
            Blocker(
                "safe_assume_init",
                path,
                line,
                end_line,
                parts.name,
                "safe fn calls assume_init* on a MaybeUninit parameter",
            )
        )
    if in_test:
        return out
    if parts.vis and CLOSURE_REF_PARAM.search(sig):
        direct = _body_has_unguarded_unsafe_ref(parts.body, data)
        delegated = (
            not direct
            and not RUNTIME_GUARD.search(body_txt)
            and any(
                re.search(rf"\b{re.escape(h)}\s*\(", body_txt)
                for h in ctx.helpers
                if h != parts.name and h not in GENERIC_NAMES
            )
        )
        if direct or delegated:
            out.append(
                Blocker(
                    "safe_closure_unsafe",
                    path,
                    line,
                    end_line,
                    parts.name,
                    "non-private safe fn lends an unsafe-derived borrow to an arbitrary closure",
                )
            )
    for cname in _closure_param_names(parts.params, data):
        if any(
            sub.type == "unsafe_block"
            and re.search(
                rf"\b{re.escape(cname)}\s*\(",
                utxt := data[sub.start_byte : sub.end_byte].decode(
                    "utf-8", errors="replace"
                ),
            )
            and (".with_" in utxt or ".for_each_" in utxt)
            for sub in walk(parts.body)
        ):
            out.append(
                Blocker(
                    "safe_closure_in_unsafe",
                    path,
                    line,
                    end_line,
                    parts.name,
                    f"safe fn invokes caller closure `{cname}` inside an unsafe borrow block",
                )
            )
            break
    ret_txt = data[parts.params.end_byte : parts.body.start_byte].decode(
        "utf-8", errors="replace"
    )
    params_txt = data[parts.params.start_byte : parts.params.end_byte].decode(
        "utf-8", errors="replace"
    )
    ret_lts = set(RET_LIFETIME.findall(ret_txt)) - {"static"}
    if parts.vis and ret_lts and not SERVICES_RET.search(ret_txt):
        bound = set(ANY_LIFETIME.findall(params_txt)) | enclosing_impl_lifetimes(
            node, data
        )
        if (ret_lts - bound) and any(
            sub.type == "unsafe_block" for sub in walk(parts.body)
        ):
            out.append(
                Blocker(
                    "safe_unbounded_lifetime",
                    path,
                    line,
                    end_line,
                    parts.name,
                    "non-private safe fn returns &'a reference with caller-chosen lifetime from unsafe",
                )
            )
    return out


def _clone_from_blockers(
    txt_full: str, path: str, derived_heap: set[str], t_ranges: list[tuple[int, int]]
) -> list[Blocker]:
    if not derived_heap or ".clone_from(" not in txt_full:
        return []
    used_dh = [
        s
        for s in derived_heap
        if re.search(rf"\bVec\s*<\s*{re.escape(s)}\s*>", txt_full)
    ]
    if not used_dh:
        return []
    joined = ",".join(sorted(used_dh))
    return [
        Blocker(
            "clone_from_derived_heap",
            path,
            i,
            i,
            f"clone_from:{i}",
            f"clone_from on Vec<{joined}> with #[derive(Clone)] over heap fields",
        )
        for i, raw in enumerate(txt_full.splitlines(), 1)
        if not in_ranges(i, t_ranges)
        and ".clone_from(" in raw
        and not raw.strip().startswith("//")
    ]


def find_blockers_in_blob(
    data: bytes, path: str, derived_heap: set[str]
) -> list[Blocker]:
    """Detect high-precision mechanical unsafe/allocation blockers in one Rust file."""
    tree = RUST_PARSER.parse(data)
    file_is_test = is_test_path(path)
    t_ranges = test_line_ranges(data) if not file_is_test else []
    helpers = _unsafe_ref_helpers(tree.root_node, data)
    ctx = _FileCtx(data, path, helpers)
    out: list[Blocker] = []

    for node in walk(tree.root_node):
        if node.type == "attribute_item":
            attr = data[node.start_byte : node.end_byte].decode(
                "utf-8", errors="replace"
            )
            if ALLOW_UNSAFE.search(attr):
                out.append(
                    Blocker(
                        "allow_unsafe_code",
                        path,
                        node.start_point[0] + 1,
                        node.end_point[0] + 1,
                        "allow(unsafe_code)",
                        'use item-scoped #[expect(unsafe_code, reason = "...")]',
                    )
                )
        elif node.type == "function_item":
            parts = _parse_fn_parts(node, data)
            in_test = file_is_test or in_ranges(node.start_point[0] + 1, t_ranges)
            out.extend(_check_safe_fn_blockers(node, parts, ctx, in_test))

    if not file_is_test:
        out.extend(
            _clone_from_blockers(
                data.decode("utf-8", errors="replace"), path, derived_heap, t_ranges
            )
        )
    return out


def extract_stage1_majors(report_bodies: list[str]) -> list[str]:
    majors: list[str] = []
    for body in report_bodies:
        section = body.split("### Earlier findings")[0]
        for line in section.splitlines():
            if re.match(r"^\s*(?:[-*]|\d+\.)\s+\*{0,2}Major\b", line):
                clean = " ".join(line.strip().split())
                majors.append(clean[:180] + ("..." if len(clean) > 180 else ""))
    return majors


def collect_added_lines(
    commits: list[str], cwd: Path
) -> tuple[list[str], dict[str, list[tuple[int, str]]], dict[str, set[int]]]:
    """Return non-merge commits, added lines by file, and touched line numbers by file."""
    non_merges = [
        sha
        for sha in commits
        if len(git_run(["rev-list", "--parents", "-n", "1", sha], cwd).split()[1:]) <= 1
    ]
    added: dict[str, list[tuple[int, str]]] = {}
    touched: dict[str, set[int]] = {}
    for sha in non_merges:
        diff = git_run(
            ["show", "--unified=0", "--format=", sha, "--", "rust/", "src/"], cwd
        )
        cur_file: str | None = None
        cur_line = 0
        for line in diff.splitlines():
            if line.startswith("+++ b/"):
                cur_file = line[6:]
            elif line.startswith("@@ "):
                if m := re.search(r"\+(\d+)", line):
                    cur_line = int(m.group(1))
            elif line.startswith("+") and not line.startswith("+++"):
                if cur_file:
                    added.setdefault(cur_file, []).append((cur_line, line[1:]))
                    touched.setdefault(cur_file, set()).add(cur_line)
                cur_line += 1
    return non_merges, added, touched


@dataclass(frozen=True)
class _RepoRange:
    head: str
    merge_base: str
    cwd: Path


@dataclass(frozen=True)
class _FileBaseline:
    fns: set[str]
    consts: set[str]


def _collect_commit_blockers(
    paths: list[str],
    repo: _RepoRange,
    touched_lines: dict[str, set[int]],
    derived_heap: set[str],
) -> tuple[list[Blocker], dict[str, _FileBaseline]]:
    blockers: list[Blocker] = []
    seen: set[tuple[str, str, str]] = set()
    baselines: dict[str, _FileBaseline] = {}
    for path in paths:
        if not is_rust_crate_file(path):
            continue
        after = git_show_bytes(repo.head, path, repo.cwd)
        if after is None:
            continue
        before = git_show_bytes(repo.merge_base, path, repo.cwd) or b""
        btxt = before.decode("utf-8", errors="replace")
        if btxt:
            baselines[path] = _FileBaseline(
                {
                    m.group(1)
                    for r in btxt.splitlines()
                    if (m := FN_DECL.match(r.strip()))
                },
                {
                    mc.group(1)
                    for r in btxt.splitlines()
                    if (mc := CONST_DECL.match(r.strip()))
                },
            )
        base_keys = {
            (b.kind, b.name) for b in find_blockers_in_blob(before, path, derived_heap)
        }
        before_set = {ln.strip() for ln in btxt.splitlines()}
        after_lines = after.decode("utf-8", errors="replace").splitlines()
        t_lines = touched_lines.get(path, set())
        for b in find_blockers_in_blob(after, path, derived_heap):
            is_new = (b.kind, b.name) not in base_keys
            lo = b.line if b.kind == "allow_unsafe_code" else max(1, b.line - 3)
            is_touched = any(
                0 < tl <= len(after_lines)
                and after_lines[tl - 1].strip() not in before_set
                for tl in t_lines
                if lo <= tl <= b.end_line
            )
            if (is_new or is_touched) and (b.kind, b.path, b.name) not in seen:
                seen.add((b.kind, b.path, b.name))
                blockers.append(b)
    return blockers, baselines


def _scan_rust_decl(
    path: str,
    ln: int,
    stripped: str,
    symbols: WorkspaceSymbols,
    baseline: _FileBaseline,
) -> tuple[str, RiskSite] | None:
    hit: tuple[str, RiskSite] | None = None
    if m := FN_DECL.match(stripped):
        nm = m.group(1)
        if nm not in GENERIC_NAMES and nm not in baseline.fns:
            others = [
                loc
                for loc in symbols.fn_index.get(nm, [])
                if not loc.startswith(f"{path}:")
            ]
            hit = (
                ("dup", RiskSite(path, ln, f"fn {nm} also exists at {others[0]}"))
                if others
                else ("helper", RiskSite(path, ln, f"fn {nm}"))
            )
    elif mc := CONST_DECL.match(stripped):
        nm, rhs = mc.group(1), mc.group(2)
        if nm not in baseline.consts:
            others = [
                loc
                for loc in symbols.const_index.get(nm, [])
                if not loc.startswith(f"{path}:")
            ]
            if others:
                hit = (
                    "dup",
                    RiskSite(path, ln, f"const {nm} also exists at {others[0]}"),
                )
            elif HEX_LITERAL.search(rhs):
                hit = (
                    "dup",
                    RiskSite(
                        path,
                        ln,
                        f"const {nm} uses hex literal ({rhs.strip()[:30]}); check SDK/shared crate",
                    ),
                )
            else:
                hit = ("helper", RiskSite(path, ln, f"const {nm}"))
    return hit


@dataclass(frozen=True)
class _LineTarget:
    path: str
    line: int
    stripped: str
    in_test: bool


def _scan_rust_added_line(
    target: _LineTarget,
    symbols: WorkspaceSymbols,
    baseline: _FileBaseline,
    buckets: dict[str, list[RiskSite]],
) -> None:
    if not target.in_test:
        if hit := _scan_rust_decl(
            target.path, target.line, target.stripped, symbols, baseline
        ):
            buckets[hit[0]].append(hit[1])
        if ALLOC_SITE.search(target.stripped):
            buckets["alloc"].append(
                RiskSite(target.path, target.line, target.stripped[:90])
            )
        if ASSERT_SITE.search(target.stripped):
            buckets["assert"].append(
                RiskSite(target.path, target.line, target.stripped[:90])
            )
    if UNSAFE_SITE.search(target.stripped):
        buckets["unsafe"].append(
            RiskSite(target.path, target.line, target.stripped[:90])
        )


def audit_commits(
    commits: list[str],
    head: str,
    base_ref: str,
    cwd: Path,
    stage1_reports: list[str] | None = None,
) -> AuditResult:
    resolved_commits = [
        git_run(["rev-parse", "--verify", c], cwd).strip() for c in commits
    ]
    resolved_head = git_run(["rev-parse", "--verify", head], cwd).strip()
    merge_base = git_run(["merge-base", base_ref, resolved_head], cwd).strip()
    repo = _RepoRange(resolved_head, merge_base, cwd)

    non_merges, added_by_file, touched_lines = collect_added_lines(
        resolved_commits, cwd
    )
    symbols = workspace_index(resolved_head, cwd)
    blockers, baselines = _collect_commit_blockers(
        sorted(added_by_file), repo, touched_lines, symbols.derived_heap
    )
    empty_base = _FileBaseline(set(), set())
    buckets: dict[str, list[RiskSite]] = {
        "dup": [],
        "helper": [],
        "alloc": [],
        "assert": [],
        "unsafe": [],
    }
    non_test_added = 0
    for path, lines in sorted(added_by_file.items()):
        if not path.endswith((".rs", ".cpp", ".hpp", ".h")):
            continue
        ftest = is_test_path(path) or path.startswith("src/tests/")
        t_ranges: list[tuple[int, int]] = []
        if path.endswith(".rs") and not ftest:
            if blob := git_show_bytes(resolved_head, path, cwd):
                t_ranges = test_line_ranges(blob)
        baseline = baselines.get(path, empty_base)
        for ln, raw in lines:
            stripped = raw.strip()
            if not stripped or stripped.startswith("//"):
                continue
            in_test = ftest or in_ranges(ln, t_ranges)
            if not in_test:
                non_test_added += 1
            if not path.endswith(".rs"):
                if not in_test and CPP_ALLOC_SITE.search(stripped):
                    buckets["alloc"].append(RiskSite(path, ln, stripped[:90]))
                continue
            _scan_rust_added_line(
                _LineTarget(path, ln, stripped, in_test), symbols, baseline, buckets
            )

    return AuditResult(
        commits=resolved_commits,
        non_merge_commits=non_merges,
        head=resolved_head,
        non_test_added_lines=non_test_added,
        blockers=blockers,
        dup_symbols=buckets["dup"],
        new_helpers=buckets["helper"],
        allocations=buckets["alloc"],
        assertions=buckets["assert"],
        unsafe_sites=buckets["unsafe"],
        stage1_majors=extract_stage1_majors(stage1_reports or []),
    )


def _format_site_section(
    lines: list[str], title: str, sites: list[RiskSite], limit: int
) -> None:
    if not sites:
        return
    lines.append(f"\n{title} ({len(sites)}):")
    for site in sites[:limit]:
        lines.append(f"  - {site.path}:{site.line}: {site.text}")
    if len(sites) > limit:
        lines.append(f"  ... (+{len(sites) - limit} more)")


def format_report(result: AuditResult) -> str:
    lines = [
        f"Fix-commit audit at {result.head[:10]} "
        f"({len(result.non_merge_commits)} non-merge fix commit(s), "
        f"{result.non_test_added_lines} added non-test line(s)):"
    ]
    if result.blockers:
        lines.append(f"\nBLOCKERS ({len(result.blockers)} — must fix before re-check):")
        for b in result.blockers:
            lines.append(f"  - [{b.kind}] {b.path}:{b.line} ({b.name}): {b.detail}")
    _format_site_section(
        lines,
        "Duplicate/literal symbol hits — verify reuse vs shared crate",
        result.dup_symbols,
        15,
    )
    _format_site_section(
        lines,
        "New non-test helpers/constants — search rust/ for shared owner",
        result.new_helpers,
        15,
    )
    _format_site_section(
        lines,
        "New non-test allocations/clones — docs/porting.md forbids ANY per-call "
        "Vec/to_vec/clone/std::vector absent in pinned 15.3, including UI/dropdown/options paths",
        result.allocations,
        15,
    )
    _format_site_section(
        lines,
        "New non-test assertions — verify present in pinned 15.3",
        result.assertions,
        10,
    )
    _format_site_section(
        lines,
        "Changed unsafe sites — verify lifetime/thread/alias contracts",
        result.unsafe_sites,
        12,
    )
    if result.stage1_majors:
        lines.append(
            f"\nStage-1 Major findings ({len(result.stage1_majors)} — verify every site & remedy complete):"
        )
        for i, major in enumerate(result.stage1_majors, 1):
            lines.append(f"  {i}. {major}")
    return "\n".join(lines)


def audit_blockers_at_head(head: str, base_ref: str, cwd: Path) -> AuditResult:
    """Check all Rust crate files changed between merge-base and head for hard blockers."""
    resolved_head = git_run(["rev-parse", "--verify", head], cwd).strip()
    merge_base = git_run(["merge-base", base_ref, resolved_head], cwd).strip()
    changed = git_run(
        ["diff", "--name-only", merge_base, resolved_head, "--", "rust/"], cwd
    ).splitlines()
    symbols = workspace_index(resolved_head, cwd)
    blockers: list[Blocker] = []
    seen: set[tuple[str, str, str]] = set()
    for path in sorted(changed):
        if not is_rust_crate_file(path):
            continue
        after = git_show_bytes(resolved_head, path, cwd)
        if after is None:
            continue
        before = git_show_bytes(merge_base, path, cwd) or b""
        base_keys = {
            (b.kind, b.name)
            for b in find_blockers_in_blob(before, path, symbols.derived_heap)
        }
        for b in find_blockers_in_blob(after, path, symbols.derived_heap):
            if (b.kind, b.name) not in base_keys and (
                b.kind,
                b.path,
                b.name,
            ) not in seen:
                seen.add((b.kind, b.path, b.name))
                blockers.append(b)
    return AuditResult(
        commits=[resolved_head],
        non_merge_commits=[resolved_head],
        head=resolved_head,
        non_test_added_lines=0,
        blockers=blockers,
        dup_symbols=[],
        new_helpers=[],
        allocations=[],
        assertions=[],
        unsafe_sites=[],
        stage1_majors=[],
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commits", nargs="+", metavar="SHA")
    parser.add_argument(
        "--head", help="head commit (default: last commit in --commits)"
    )
    parser.add_argument("--base-ref", default="origin/rust-migration")
    parser.add_argument(
        "--findings-file", type=Path, help="JSON list of Stage-1 report texts"
    )
    parser.add_argument(
        "--blockers-only",
        action="store_true",
        help="scan all PR-changed rust/ files vs merge-base for hard mechanical blockers only",
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parents[1],
        help="git repository root (default: checkout containing this script)",
    )
    parser.add_argument("--json", action="store_true", help="emit JSON result")
    args = parser.parse_args(argv)

    cwd = args.repo_root.resolve()
    if args.blockers_only:
        result = audit_blockers_at_head(args.head or "HEAD", args.base_ref, cwd)
    else:
        if not args.commits:
            parser.error("--commits is required unless --blockers-only is set")
        stage1: list[str] = []
        if args.findings_file is not None:
            stage1 = json.loads(args.findings_file.read_text())
        result = audit_commits(
            args.commits,
            args.head or args.commits[-1],
            args.base_ref,
            cwd,
            stage1_reports=stage1,
        )
    if args.json:
        payload: dict[str, Any] = asdict(result)
        payload["needs_audit"] = result.needs_audit
        payload["report"] = format_report(result)
        print(json.dumps(payload, indent=2))
    else:
        print(format_report(result))
    return 1 if result.blockers else 0


if __name__ == "__main__":
    raise SystemExit(main())
