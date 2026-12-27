#!/usr/bin/env python3
"""Reject weaker lint configuration and new Rust/Python suppressions against base."""

import argparse
import ast
import io
import json
import operator
import re
import subprocess
import sys
import tempfile
import tokenize
import tomllib
from collections import Counter
from collections.abc import Container
from functools import lru_cache, partial
from pathlib import Path
from typing import Any

import vcs
from cleanup_contract import (
    ACCEPTED,
    MISSING,
    UNSAFE,
    Excepted,
    Ledger,
    carry_hints,
    checked_carries,
    context,
    default_event,
    folded_records,
    pending_fails,
    retire,
    review_state,
    rule_name,
    run,
    tracked,
    write,
)
from code_lines import persist_repo_masks, without_comments
from rust_syntax import PARSER, TS, Node, nodes, syntax_trees
from stacked_base import gate_base
from vcs import git

ROOT = Path(__file__).resolve().parents[1]
RANK = {"allow": 0, "warn": 1, "deny": 2, "forbid": 3}
LINT_GROUPS = {
    "all",
    "cargo",
    "complexity",
    "correctness",
    "deprecated_safe",
    "future_incompatible",
    "keyword_idents",
    "let_underscore",
    "nonstandard_style",
    "nursery",
    "pedantic",
    "perf",
    "restriction",
    "refining_impl_trait",
    "rust_2018_compatibility",
    "rust_2018_idioms",
    "rust_2021_compatibility",
    "rust_2024_compatibility",
    "style",
    "suspicious",
    "unknown_or_malformed_diagnostic_attributes",
    "unused",
    "warnings",
}
# Faithful native casts; see #806.
FIDELITY = {
    "clippy::cast_possible_truncation",
    "clippy::cast_possible_wrap",
    "clippy::cast_sign_loss",
}
CONFIG_NAMES = {
    "Cargo.toml",
    "ruff.toml",
    ".ruff.toml",
    "pyproject.toml",
    "clippy.toml",
    ".clippy.toml",
    "rust-toolchain.toml",
    "ty.toml",
}


def lint_config(path: str, data: dict[str, Any]) -> dict[str, Any]:
    """Include discovered overrides, excluding unrelated package metadata."""
    if Path(path).name == "Cargo.toml":
        return {
            "lints": data.get("lints", {}),
            "workspace": {"lints": data.get("workspace", {}).get("lints", {})},
        }
    if Path(path).name == "pyproject.toml":
        return {name: data.get("tool", {}).get(name, {}) for name in ("ruff", "ty")}
    return data


# Thresholds of Clippy lints the debt collector no longer runs (steering 33):
# a faithful port keeps the original's function length and nesting.
RETIRED_THRESHOLDS = {
    "too-many-lines-threshold",
    "cognitive-complexity-threshold",
    "excessive-nesting-threshold",
}


def lint_level(value: object) -> str | None:
    """The lint level string of a Rust lint entry (`\"warn\"` or `{level = \"warn\"}`)."""
    if isinstance(value, str) and value in RANK:
        return value
    if isinstance(value, dict) and set(value) <= {"level", "priority"}:
        level = value.get("level")
        if isinstance(level, str) and level in RANK:
            return level
    return None


def newer_release(before: object, after: object) -> bool:
    """Whether a pinned toolchain moves to a newer release, whose debt the lint
    ratchet then compares."""
    versions = [
        tuple(map(int, value.split(".")))
        for value in (before, after)
        if isinstance(value, str) and re.fullmatch(r"\d+\.\d+\.\d+", value)
    ]
    return len(versions) == 2 and versions[0] < versions[1]


def permitted_change(key: str, before: object, after: object) -> bool:
    if (
        (key in RETIRED_THRESHOLDS and after is None)
        or (key == "workspace" and before is None and after is True)
        or (key == "non_upper_case_globals" and before is None and after == "allow")
    ):
        # Retired threshold, new crate's `[lints] workspace = true`, or
        # original enumerator casing (`docs/porting.md`).
        return True
    if key in ("select", "extend-select", "disallowed-macros") and isinstance(
        after, list
    ):
        # Adding a disallowed macro strengthens the policy (#891).
        return (before is None and key == "disallowed-macros") or (
            isinstance(before, list) and set(map(str, before)) <= set(map(str, after))
        )
    if key in ("ignore", "extend-ignore", "exclude", "extend-exclude"):
        return (
            isinstance(before, list)
            and isinstance(after, list)
            and set(after) <= set(before)
        )
    if (after_level := lint_level(after)) is not None:
        before_level = lint_level(before)
        return (before is None or before_level is not None) and RANK[
            after_level
        ] >= RANK.get(before_level or "", 1)
    thresholds = (
        "too-many-lines-threshold",
        "too-many-arguments-threshold",
        "cognitive-complexity-threshold",
        "excessive-nesting-threshold",
        "max-complexity",
        "max-returns",
        "max-branches",
        "max-args",
        "max-statements",
    )
    return (key == "channel" and newer_release(before, after)) or (
        key in thresholds
        and isinstance(before, int)
        and isinstance(after, int)
        and after <= before
    )


def config_errors(
    old: dict[str, Any], new: dict[str, Any], path: str = ""
) -> list[str]:
    """Conservatively reject unclassified policy edits; strengthening is allowed."""
    errors = []
    for key in old.keys() | new.keys():
        before, after = old.get(key), new.get(key)
        name = path + "." + key
        if before == after:
            continue
        if (
            isinstance(before, dict)
            and isinstance(after, dict)
            and lint_level(before) is None
            and lint_level(after) is None
        ):
            errors.extend(config_errors(before, after, name))
        elif not permitted_change(key, before, after):
            errors.append(
                f"weakened or unclassified lint policy: {name}: {before!r} -> {after!r}"
            )
    return errors


def item_scope(node: Node) -> str:
    """Name the actual attribute target and its enclosing named items."""
    kinds = {
        "function_item": "fn",
        "function_signature_item": "fn",
        "struct_item": "struct",
        "enum_item": "enum",
        "mod_item": "mod",
        "trait_item": "trait",
        "const_item": "const",
        "static_item": "static",
        "type_item": "type",
        "union_item": "union",
        "enum_variant": "variant",
        "field_declaration": "field",
        "macro_definition": "macro",
    }
    parts = []
    current: Node | None = node
    while current:
        if current.type == "impl_item":
            header = without_comments(current.text.decode(), "x.rs").split("{", 1)[0]
            parts.append(" ".join(header.split()))
        elif current.type in kinds:
            name = current.child_by_field_name("name")
            if name:
                parts.append(f"{kinds[current.type]} {name.text.decode()}")
        elif current is node:
            return "module"  # Non-item/macro token targets have no reviewed scope.
        current = current.parent
    return " > ".join(reversed(parts)) or "module"


COMMENTS = ("line_comment", "block_comment")
# Found by the parser's own search: walking every node in Python was most of a
# file's cost.
ATTRIBUTES = TS.Query(PARSER.language, "(attribute_item) @attribute")


def attribute_scopes(path: str, text: str) -> dict[tuple[int, int], str]:
    """Associate outer attributes with siblings, never text in later strings/items."""
    scopes = {}
    root = syntax_trees({path: text})[path]
    for attribute in TS.QueryCursor(ATTRIBUTES).captures(root).get("attribute", []):
        target = attribute.next_named_sibling
        while target and target.type in ("attribute_item", *COMMENTS):
            target = target.next_named_sibling
        if target:
            scopes[attribute.start_point] = item_scope(target)
    return scopes


MACROS = TS.Query(PARSER.language, "(macro_definition) @macro")
# What follows the `]` of an attribute on a module, strings masked.
ON_MODULE = re.compile(r"\](?:\s*#\[[^\]]*\])*[^;{}()=]*(?:\([^)]*\)\s*)?\bmod\b")

Point = tuple[int, int]


def macro_scopes(path: str, text: str) -> list[tuple[Point, Point, str]]:
    """The span and scope of each `macro_rules!`: its body is tokens, whose attributes
    have no parsed target, so the macro is the named item they are reviewed with."""
    if "macro_rules!" not in text:
        return []
    root = syntax_trees({path: text})[path]
    return [
        (node.start_point, node.end_point, item_scope(node))
        for node in TS.QueryCursor(MACROS).captures(root).get("macro", [])
    ]


# What follows an attribute's `]` on a record of `shared_records!`, strings masked:
# further attributes, the C++ name, its group, and the item the macro declares.
SHARED_RECORD = re.compile(
    r"\](?:\s*#\[[^\]]*\])*[\s\"]*\[[\s\"]*\]\s*=>\s*pub\s+(struct|union)\s+(\w+)"
)


def rust_attributes(path: str, text: str) -> list[tuple[str, str, str]]:
    """Each suppressed rule's site, `reason` text, and attribute keyword.

    A site spells `allow` and `expect` alike as `allow`: the Clippy ratchet
    holds the keyword, and lint policy counts suppressions. The keyword is
    returned separately because only `#[expect(unsafe_code, reason = "...")]`
    is exempt from JSON suppression records.
    """
    rows = []
    masked = without_comments(text, path, strings=True)
    scopes = attribute_scopes(path, text)
    macros = macro_scopes(path, text)
    for match in re.finditer(r"#\s*!?\s*\[([^\]]*)\]", masked, re.S):
        for allow in re.finditer(r"\b(allow|expect)\s*\(([^)]*)\)", match[1]):
            rules = re.sub(r",?\s*reason\s*=.*", "", allow[2], flags=re.S)
            offset = match.start(1)
            raw = text[offset + allow.start(2) : offset + allow.end(2)]
            reason = re.search(r'\breason\s*=\s*"((?:[^"\\]|\\.)*)"', raw)
            prefix = text[: match.start()]
            point = (prefix.count("\n"), len(prefix.rsplit("\n", 1)[-1].encode()))
            scope = scopes.get(point, "module")
            for start, end, name in macros:
                if start <= point < end and not ON_MODULE.match(
                    masked, match.end() - 1
                ):
                    scope = name
            if record := SHARED_RECORD.match(masked, match.end() - 1):
                scope = f"{record[1]} {record[2]}"
            if re.match(r"#\s*!", masked[match.start() :]):
                scope = "module"
            keyword = allow[1]
            note = reason[1].strip() if reason else ""
            for rule in rules.split(","):
                if rule.strip():
                    # `expect` is spelled `allow`: one key and count for both.
                    site = f"{path} | {scope} | allow {rule.strip()}"
                    rows.append((site, note, keyword))
    return rows


def rust_suppressions(path: str, text: str) -> Counter[str]:
    return Counter(site for site, _, _ in rust_attributes(path, text))


def exempt_suppression(site: str, keyword: str, reason: str) -> bool:
    """Whether one attribute exempts its item-scoped site from JSON records."""
    if not reason or not item_scoped(site):
        return False
    rule = rule_name(site)
    return rule in FIDELITY or (rule == UNSAFE and keyword == "expect")


def _exempt_sites(attrs: list[tuple[str, str, str]]) -> set[str]:
    """Sites whose every attribute in a file satisfies `exempt_suppression`."""
    entries: dict[str, list[tuple[str, str]]] = {}
    for site, reason, keyword in attrs:
        entries.setdefault(site, []).append((keyword, reason))
    return {
        site
        for site, pairs in entries.items()
        if all(exempt_suppression(site, keyword, reason) for keyword, reason in pairs)
    }


def fidelity_sites(files: dict[str, str]) -> set[str]:
    """Item-scoped fidelity and reasoned `#[expect(unsafe_code)]` suppressions."""
    found: set[str] = set()
    for path, text in files.items():
        if path.endswith(".rs"):
            found.update(_exempt_sites(rust_attributes(path, text)))
    return found


def python_suppressions(path: str, text: str) -> Counter[str]:
    rows: Counter[str] = Counter()
    tree = ast.parse(text)
    functions = [
        n
        for n in ast.walk(tree)
        if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))
    ]
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        if token.type != tokenize.COMMENT:
            continue
        match = re.search(r"#\s*(?:ruff:\s*)?noqa\b(.*)", token.string, re.I)
        if match:
            scope = ".".join(
                n.name
                for n in sorted(functions, key=lambda n: n.lineno)
                if n.lineno <= token.start[0] <= (n.end_lineno or n.lineno)
            )
            rows[f"{path} | {scope} | noqa{match[1].strip()}"] += 1
    return rows


def suppressions(files: dict[str, str]) -> Counter[str]:
    rows: Counter[str] = Counter()
    for path, text in files.items():
        scanner = rust_suppressions if path.endswith(".rs") else python_suppressions
        rows.update(scanner(path, text))
    return rows


def inventory(revision: str | None) -> dict[str, str]:
    paths = [
        path
        for path in (
            git(
                "ls-tree", "-r", "--name-only", revision, "rust/", "tools/"
            ).splitlines()
            if revision
            else git("ls-files", "rust/", "tools/").splitlines()
        )
        if path.endswith((".rs", ".py")) and (revision or (ROOT / path).is_file())
    ]
    if revision:
        return vcs.blobs(revision, paths, cwd=ROOT)
    return {path: (ROOT / path).read_text() for path in paths}


def suppression_diff(
    before_files: dict[str, str], after_files: dict[str, str]
) -> tuple[Counter[str], Counter[str], set[str]]:
    """Compute suppressions for changed files and exempt sites on added Rust sites.

    Identical (path, text) entries cancel out in `after - before`; only when a
    new suppression remains do we scan unchanged files so carry checking sees
    full inventories."""
    changed_paths = {
        path
        for path in before_files.keys() | after_files.keys()
        if before_files.get(path) != after_files.get(path)
    }
    before_diff: Counter[str] = Counter()
    after_diff: Counter[str] = Counter()
    reasoned: set[str] = set()
    for path in changed_paths:
        old = before_files.get(path)
        new = after_files.get(path)
        if old is not None:
            before_diff.update(
                rust_suppressions(path, old)
                if path.endswith(".rs")
                else python_suppressions(path, old)
            )
        if new is not None:
            if path.endswith(".rs"):
                attrs = rust_attributes(path, new)
                after_diff.update(site for site, _, _ in attrs)
                reasoned.update(_exempt_sites(attrs))
            else:
                after_diff.update(python_suppressions(path, new))
    if not {site for site in (after_diff - before_diff) if site not in reasoned}:
        return before_diff, after_diff, reasoned
    before = suppressions(before_files)
    after = Counter(after_diff)
    for path, text in after_files.items():
        if path in changed_paths:
            continue
        scanner = rust_suppressions if path.endswith(".rs") else python_suppressions
        after.update(scanner(path, text))
    # Unchanged files cannot have new suppressions, so reasoned only matters on changed files.
    return before, after, reasoned


def item_scoped(site: str) -> bool:
    """A named Rust item below module level, suppressing one lint, not a group."""
    path, scope, _ = site.rsplit(" | ", 2)
    return (
        path.endswith(".rs")
        and scope != "module"
        and not scope.rsplit(" > ", 1)[-1].startswith("mod ")
        and rule_name(site).rsplit("::", 1)[-1] not in LINT_GROUPS
    )


def carry_rule(site: str) -> tuple[str, bool]:
    """Carries keep the suppression and cannot broaden an item to a module."""
    return site.rsplit(" | ", 1)[1], item_scoped(site)


@lru_cache(maxsize=8)
def items_by_scope(path: str, text: str) -> dict[str, list[Node]]:
    """Every item of the file by scope. One parse serves all the sites compared
    in a file version: a parse per site made `ci.py state` take minutes."""
    found: dict[str, list[Node]] = {}
    for node in nodes(syntax_trees({path: text})[path]):
        if node.type.endswith("_item") or node.type == "macro_definition":
            found.setdefault(item_scope(node), []).append(node)
    return found


def scope_code(path: str, text: str, scope: str) -> list[str] | None:
    """The tokens of the items the scope names, with their outer attributes,
    without comments: a reworded `SAFETY` line or `# Safety` section leaves the
    accepted body's argument where it was, and literals keep every byte."""
    items = items_by_scope(path, text).get(scope, [])
    if not items or scope == "module":
        return None
    tokens: list[str] = []
    for node in items:
        first = node
        while (previous := first.prev_named_sibling) is not None and previous.type in (
            "attribute_item",
            *COMMENTS,
        ):
            first = previous
        sibling: Node | None = first
        while sibling is not None:
            tokens += code_tokens(sibling)
            sibling = None if sibling == node else sibling.next_sibling
    return tokens


def code_tokens(node: Node) -> list[str]:
    """Leaf token texts below `node`, skipping comment subtrees.

    A literal is one token spelled in full, and a macro's input is its exact
    source, comments and spacing included: `stringify!` sees both.
    """
    tokens, stack = [], [node]
    while stack:
        current = stack.pop()
        if current.type in COMMENTS:
            continue
        if (names := lint_list(current)) is not None:
            tokens += names
        elif current.type.endswith("_literal") or current.type == "token_tree":
            tokens.append(current.text.decode())
        elif current.child_count == 0:
            tokens.append(current.text.decode())
        else:
            stack.extend(reversed(current.children))
    return tokens


def attribute_tokens(node: Node) -> list[str]:
    """An attribute's leaf tokens, each literal spelled in full, without
    comments; its token trees are read through, unlike a macro's input."""
    tokens, stack = [], [node]
    while stack:
        current = stack.pop()
        if current.type in COMMENTS:
            continue
        if current.type.endswith("_literal") or current.child_count == 0:
            tokens.append(current.text.decode())
        else:
            stack.extend(reversed(current.children))
    return tokens


def lint_call(name: Node, arguments: Node) -> list[str] | None:
    """`allow(...)` or `expect(...)` in an attribute position read as its lint
    list alone, or None for any other meta item."""
    if name.type != "identifier" or name.text.decode() not in ("allow", "expect"):
        return None
    if arguments.type != "token_tree":
        return None
    rules: list[list[str]] = [[]]
    for token in attribute_tokens(arguments)[1:-1]:
        if token == ",":
            rules.append([])
        else:
            rules[-1].append(token)
    names = ["".join(rule) for rule in rules if rule and rule[0] != "reason"]
    return ["lints(", *names, ")"]


def meta_tokens(items: list[Node]) -> tuple[list[str], bool]:
    """The tokens of a meta item list, each lint call in an attribute
    position folded, and whether one was: `cfg_attr` attributes nest such a
    list, while a macro's input, such as `stringify!(allow(x))`, is kept."""
    tokens: list[str] = []
    found = False
    index = 0
    while index < len(items):
        item, following = items[index], items[index + 1 : index + 2]
        if following and (folded := lint_call(item, following[0])) is not None:
            tokens += folded
            found = True
            index += 2
            continue
        if (
            following
            and item.type == "identifier"
            and item.text.decode() == "cfg_attr"
            and following[0].type == "token_tree"
        ):
            inner, nested = meta_tokens(list(following[0].children))
            tokens += ["cfg_attr", *inner]
            found = found or nested
            index += 2
            continue
        tokens += attribute_tokens(item)
        index += 1
    return tokens, found


def lint_list(node: Node) -> list[str] | None:
    """The tokens of an attribute holding `allow(...)` or `expect(...)` at an
    attribute position, itself or inside `cfg_attr`, each such call read as
    its lint list alone; None for any other node.

    The keyword and the `reason` are wording, as a comment is: converting an
    accepted item's `allow` to an `expect` with a reason leaves its code. The
    rest of the attribute, such as a `cfg_attr` condition, a sibling's literal
    or a macro's input, keeps every token and byte.
    """
    if node.type != "attribute":
        return None
    tokens, found = meta_tokens(
        [child for child in node.children if child.type not in COMMENTS]
    )
    return tokens if found else None


def same_code(path: str, old: str, new: str, scope: str) -> bool:
    """Whether the scope's items have the same code in both texts."""
    before = scope_code(path, old, scope)
    return before is not None and before == scope_code(path, new, scope)


def _resolve_commit(revision: str) -> str:
    """Resolve a revision to a commit SHA, or exit non-zero on stderr."""
    try:
        return git("rev-parse", "--verify", f"{revision}^{{commit}}").strip()
    except subprocess.CalledProcessError as error:
        raise SystemExit(f"cannot resolve commit {revision}") from error


def _commit_blob(
    revision: str, path: str, cache: dict[tuple[str, str], str | None]
) -> str | None:
    """Read and cache a file's text at `revision`, or None when absent."""
    key = (revision, path)
    if key not in cache:
        try:
            cache[key] = git("show", f"{revision}:{path}")
        except subprocess.CalledProcessError:
            cache[key] = None
    return cache[key]


def _unsafe_sites(path: str, text: str) -> set[str]:
    """All item-scoped `unsafe_code` sites (`allow` or `expect`) in one file."""
    if UNSAFE not in text:
        return set()
    return {
        site
        for site, _, _ in rust_attributes(path, text)
        if rule_name(site) == UNSAFE and item_scoped(site)
    }


def _exempt_unsafe_sites(path: str, text: str) -> set[str]:
    """Item-scoped `#[expect(unsafe_code, reason = "...")]` sites in one file."""
    return {
        site
        for site in _exempt_sites(rust_attributes(path, text))
        if rule_name(site) == UNSAFE
    }


def _file_changed_unsafe(
    path: str,
    commit_sha: str,
    parents: list[str],
    blobs: dict[tuple[str, str], str | None],
) -> set[str]:
    """Item-scoped `unsafe_code` sites added or changed in one file at `commit_sha`."""
    c_text = _commit_blob(commit_sha, path, blobs)
    if c_text is None:
        return set()
    c_sites = _unsafe_sites(path, c_text)
    if not c_sites:
        return set()
    p1 = parents[0]
    p2 = parents[1] if len(parents) >= 2 else None
    p2_text = _commit_blob(p2, path, blobs) if p2 is not None else None
    if p2_text is not None and c_text == p2_text:
        return set()
    p1_text = _commit_blob(p1, path, blobs)
    found: set[str] = set()
    for site in c_sites:
        scope = site.rsplit(" | ", 2)[1]
        if p2_text is not None and same_code(path, p2_text, c_text, scope):
            continue
        if p1_text is None or not same_code(path, p1_text, c_text, scope):
            found.add(site)
    return found


def _commit_changed_unsafe(
    commit_sha: str,
    parents: list[str],
    blobs: dict[tuple[str, str], str | None],
) -> set[str]:
    """Exempt `unsafe_code` sites added or changed by one first-parent commit.

    For merges, files and items inherited verbatim from the second parent are
    skipped so clean base-update merges never charge the branch.
    """
    changed = git(
        "diff",
        "--name-only",
        "--diff-filter=ACMRT",
        "-z",
        parents[0],
        commit_sha,
        "--",
        "rust/",
    )
    found: set[str] = set()
    for path in changed.split("\0"):
        if path.endswith(".rs"):
            found.update(_file_changed_unsafe(path, commit_sha, parents, blobs))
    return found


def changed_exempt_unsafe(before_rev: str, after_rev: str) -> list[str]:
    """Sorted exempt `unsafe_code` sites added or changed between two commits."""
    before = _resolve_commit(before_rev)
    after = _resolve_commit(after_rev)
    if before == after:
        return []
    try:
        git("merge-base", "--is-ancestor", before, after)
    except subprocess.CalledProcessError as error:
        raise SystemExit(f"{before_rev} is not an ancestor of {after_rev}") from error
    blobs: dict[tuple[str, str], str | None] = {}
    candidates: set[str] = set()
    history = git(
        "rev-list", "--first-parent", "--reverse", "--parents", f"{before}..{after}"
    )
    for line in history.splitlines():
        commit_sha, *parents = line.split()
        if parents:
            candidates.update(_commit_changed_unsafe(commit_sha, parents, blobs))
    result: list[str] = []
    for site in sorted(candidates):
        path, scope, _ = site.rsplit(" | ", 2)
        after_text = _commit_blob(after, path, blobs)
        if after_text is None or site not in _exempt_unsafe_sites(path, after_text):
            continue
        before_text = _commit_blob(before, path, blobs)
        if before_text is None or not same_code(path, before_text, after_text, scope):
            result.append(site)
    return result


def same_items(questions: list[list[str]]) -> list[bool]:
    """Whether each `[site, before, after]` names an item with equal code at both
    commits. An item or file absent at either is not equal; a failed read raises,
    so it never reads as a change."""

    @lru_cache
    def text(revision: str, path: str) -> str | None:
        commit = _resolve_commit(revision)
        if not git("ls-tree", "--name-only", commit, "--", path):
            return None
        return git("show", f"{commit}:{path}")

    answers = []
    for site, before, after in questions:
        path, scope, _ = site.rsplit(" | ", 2)
        old, new = text(before, path), text(after, path)
        answers.append(
            old is not None and new is not None and same_code(path, old, new, scope)
        )
    return answers


def merged_code(
    base_before: list[str], before: list[str], base_after: list[str]
) -> list[str] | None:
    """The tokens a three-way merge gives when the base's change to an item
    (`base_before` -> `base_after`) meets the branch's (`base_before` ->
    `before`), or None on a conflict. Each token is one JSON line, since
    literals and macro inputs may hold line breaks."""
    with tempfile.TemporaryDirectory() as directory:
        paths = []
        for name, tokens in (
            ("ours", before), ("base", base_before), ("theirs", base_after)
        ):  # fmt: skip
            path = Path(directory) / name
            path.write_text("".join(json.dumps(token) + "\n" for token in tokens))
            paths.append(str(path))
        done = subprocess.run(
            ["git", "merge-file", "-p", "--diff3", *paths],
            capture_output=True,
            text=True,
        )
    if done.returncode:
        if done.returncode < 0 or done.returncode > 127:
            raise RuntimeError(f"git merge-file failed: {done.stderr.strip()}")
        return None
    return [json.loads(line) for line in done.stdout.splitlines()]


def merged_items(questions: list[list[str]]) -> list[bool]:
    """Whether each `[site, base_before, before, base_after, after]` names an
    item whose code at `after` is exactly what the base's change to it, from
    `base_before` to `base_after`, merges cleanly into its code at `before`:
    a base update brought the rest, and the branch's own change to the item is
    the one at `before` (#1574). An item absent at `before` or `after` is not."""

    @lru_cache
    def code(revision: str, site: str) -> list[str] | None:
        path, scope, _ = site.rsplit(" | ", 2)
        commit = _resolve_commit(revision)
        if not git("ls-tree", "--name-only", commit, "--", path):
            return None
        return scope_code(path, git("show", f"{commit}:{path}"), scope)

    answers = []
    for site, base_before, before, base_after, after in questions:
        ours, theirs = code(before, site), code(after, site)
        if ours is None or theirs is None:
            answers.append(False)
            continue
        merged = merged_code(
            code(base_before, site) or [], ours, code(base_after, site) or []
        )
        answers.append(merged == theirs)
    return answers


def suppression_state(
    site: str,
    before: int,
    after: int,
    contract: tuple[str, list[dict[str, Any]], list[str], str],
) -> str:
    """Review state of a Rust item operation; never a module or lint group, nor
    `unsafe_code`, whose one form is the exempt `#[expect(..., reason = ...)]`: no
    record would bind an acceptance to the item's code."""
    if not item_scoped(site) or rule_name(site) == UNSAFE:
        return MISSING
    author, proposals, comments, head = contract
    matching = Excepted("suppression", "rust", site, before, after).proposals(proposals)
    state, _ = review_state(matching, comments, author)
    if state == ACCEPTED:
        print(f"reviewed suppression at {head}: {site} ({before} -> {after})")
    return state


def accepted_suppression(
    site: str,
    before: int,
    after: int,
    contract: tuple[str, list[dict[str, Any]], list[str], str],
) -> bool:
    """Whether a reviewer accepted this Rust item operation."""
    return suppression_state(site, before, after, contract) == ACCEPTED


def suppression_errors(
    before: Counter[str],
    after: Counter[str],
    reasoned: Container[str] = frozenset(),
    base_ref: str = "origin/rust-migration",
    event: str = "pull_request",
) -> tuple[list[str], list[dict[str, str]]]:
    """New suppressions no record explains, and the ready carries for them.

    A proposed suppression awaiting its acceptance is pending review: it is
    printed, and is an error only on an event where pending fails.
    """
    added = {site: n for site, n in (after - before).items() if site not in reasoned}
    if not added:
        return [], []
    author, proposals, comments, head = context(base_ref)
    contract = (author, folded_records(proposals), comments, head)
    errors = []
    ready = []
    for tool, suffix in (("rust", ".rs"), ("python", ".py")):
        old, new = (
            {
                site: n
                for site, n in rows.items()
                if site.split(" | ")[0].endswith(suffix)
            }
            for rows in (before, after)
        )
        ledger = Ledger(tool, old, new, carry_rule, operator.le)
        valid = checked_carries(contract[1], ledger)
        unexplained = []
        for site in sorted(added):
            if not site.split(" | ")[0].endswith(suffix) or site in valid:
                continue
            state = suppression_state(site, before[site], after[site], contract)
            if state == ACCEPTED:
                continue
            unexplained.append(site)
            if state == MISSING:
                form = (
                    '; write #[expect(unsafe_code, reason = "...")], which needs no record'
                    if rule_name(site) == UNSAFE and item_scoped(site)
                    else ""
                )
                errors.append(f"new suppression: {site} ({added[site]}){form}")
            elif pending_fails(event):
                errors.append(
                    f"new suppression: {site} ({added[site]})"
                    " lacks its reviewer's acceptance"
                )
            else:
                print(
                    f"pending review: suppression {site}"
                    " awaits its reviewer's acceptance"
                )
        ready += carry_hints(
            ledger,
            old.keys() - new.keys() - set(valid.values()),
            [site for site in unexplained if site not in old],
        )
    return errors, ready


def retire_records(base_ref: str) -> int:
    """--retire-records: the tools batch's deletion of merged records files."""
    retired = retire(base_ref)
    for path in retired:
        print(f"retired the merged records in {path}")
    print(f"retired {len(retired)} merged cleanup records files")
    return 0


def _persist_masks() -> None:
    persist_repo_masks(ROOT)


def _dispatch_mode(args: argparse.Namespace) -> int | None:
    """Run a single-shot query or maintenance mode, or None for full policy check."""
    if args.changed_exempt_unsafe:
        before_rev, after_rev = args.changed_exempt_unsafe
        print(json.dumps(changed_exempt_unsafe(before_rev, after_rev)))
        return 0
    if args.same_items:
        print(json.dumps(same_items(json.load(sys.stdin))))
        return 0
    if args.merged_items:
        print(json.dumps(merged_items(json.load(sys.stdin))))
        return 0
    if args.retire_records:
        return retire_records(args.base_ref)
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-ref", default="origin/rust-migration")
    parser.add_argument(
        "--write",
        action="store_true",
        help="record each ready carry in this branch's cleanup records file",
    )
    parser.add_argument(
        "--retire-records",
        action="store_true",
        help="delete the cleanup records files unchanged since the merge base, "
        "merged PRs' files; the tools batch runs it",
    )
    parser.add_argument(
        "--event",
        default=default_event(),
        help="the CI event (default: GITHUB_EVENT_NAME, else pull_request);"
        " a suppression pending review fails only in merge_group",
    )
    parser.add_argument(
        "--same-items",
        action="store_true",
        help="read a JSON list of [SITE, BEFORE, AFTER] from standard input and "
        "print a JSON list saying which items have equal code at both commits; "
        "an item absent at either has not",
    )
    parser.add_argument(
        "--merged-items",
        action="store_true",
        help="read a JSON list of [SITE, BASE_BEFORE, BEFORE, BASE_AFTER, AFTER] "
        "from standard input and print a JSON list saying which items at AFTER "
        "are the clean merge of the base's change to them into BEFORE",
    )
    parser.add_argument(
        "--changed-exempt-unsafe",
        nargs=2,
        metavar=("BEFORE", "AFTER"),
        help="print a JSON list of item-scoped #[expect(unsafe_code, reason = ...)]"
        " sites added or changed on branch commits between BEFORE and AFTER",
    )
    args = parser.parse_args()
    # Every mode masks comments. `ci.py` asks for the changed unsafe_code items on
    # each state, acceptances and enqueue, and most file versions recur.
    _persist_masks()
    if (status := _dispatch_mode(args)) is not None:
        return status
    args.base_ref = gate_base(args.base_ref, run=git, announce=True)
    # Quick runs lint policy on every change, so every record file is validated
    # here even when no gate needs its records.
    tracked(args.base_ref)
    errors = []
    old_paths = set(git("ls-tree", "-r", "--name-only", args.base_ref).splitlines())
    paths = set(git("ls-files").splitlines()) | old_paths
    for path in sorted(paths):
        if Path(path).name not in CONFIG_NAMES:
            continue
        before = (
            tomllib.loads(git("show", f"{args.base_ref}:{path}"))
            if path in old_paths
            else {}
        )
        after = (
            tomllib.loads((ROOT / path).read_text()) if (ROOT / path).is_file() else {}
        )
        before, after = lint_config(path, before), lint_config(path, after)
        if not before and path == "migration/lints/clippy.toml":
            # Bootstrap only these pinned thresholds, not an arbitrary config.
            expected = {"too-many-arguments-threshold": 7}
            if after != expected:
                errors.append("invalid initial Clippy thresholds")
        else:
            errors.extend(config_errors(before, after, path))
    head = inventory(None)
    before_inv = inventory(args.base_ref)
    before_rows, after_rows, reasoned = suppression_diff(before_inv, head)
    check = partial(
        suppression_errors,
        before_rows,
        after_rows,
        reasoned,
        args.base_ref,
        args.event,
    )
    found, ready = check()
    if args.write and ready:
        write(ready)
        found, _ = check()
    elif ready:
        print("record the ready carries: python3 tools/lint-policy.py --write")
    errors.extend(found)
    for error in errors:
        print(error)
    print(f"lint policy: {len(errors)} errors")
    return int(bool(errors))


if __name__ == "__main__":
    run(main)
