#!/usr/bin/env python3
"""Measure pinned Clippy/Ruff JSON as item debt that may not grow, never line keys.

Only growth fails: a new item over its threshold, or more or larger diagnostics
on an item than the merge base allows. Improvements and one-to-one renames that
do not grow pass without any record; `--write` records improvements. Debt the
merge base or an exception allows must also be recorded in the ledger by the
same change, since a merged exception allows nothing to the next: a measured
row above its recorded row fails until `--write` records it.
"""

import argparse
import ast
import hashlib
import json
import re
import subprocess
from collections import defaultdict
from collections.abc import Callable
from functools import lru_cache
from pathlib import Path

import stacked_base
from baseline_ratchet import debt_errors, exceeds
from cleanup_contract import (
    ACCEPTED,
    PENDING,
    Excepted,
    Ledger,
    carry_hints,
    checked_carries,
    context,
    default_event,
    pending_fails,
    review_state,
    run,
)
from code_lines import persist as persist_masks
from code_lines import without_comments
from rust_syntax import Node, syntax_trees
from vcs import git

import migration

ROOT = Path(__file__).resolve().parents[1]
CLIPPY = migration.CLIPPY_DEBT_LINTS
ITEM = hashlib.sha256(b"item").hexdigest()[:20]
# Counted only in production code: tests assert and unwrap legitimately (docs/porting.md).
PRODUCTION_CODES = (
    '"code":"clippy::disallowed_macros"',
    '"code":"clippy::unwrap_used"',
)
RUFF = ("C901", "PLR0911", "PLR0912", "PLR0913", "PLR0915")
VERSIONS = {"clippy": "1.99.0", "ruff": "0.16.8"}
# The CI event the gate checks for; main sets it from --event.
EVENT = "pull_request"


def compact(text: str) -> str:
    return " ".join(re.findall(r"\w+|[^\w\s]", text))


# An item's keyword, not a longer word that starts with one (`mode`) nor the raw
# identifier `r#mod`, and the header up to its body.
RUST_ITEM = re.compile(
    r"(?<!r#)\b((?:fn|mod|impl|trait|struct|enum)\b|macro_rules!)\s*([^;{}]*?)(?=[{;])"
)


@lru_cache(maxsize=512)
def rust_items(path: str, text: str) -> tuple[str, list[tuple[int, int, str]]]:
    """Lexical named-item scopes, with balanced bodies and qualified impl names.

    This is an identity parser, not an ABI or Rust semantic parser. Macro sites
    retain their expansion-site token context and occurrence multiplicity.
    """
    clean = without_comments(text, path, strings=True)
    pairs: dict[int, int] = {}
    stack = []
    for match in re.finditer(r"[{}]", clean):
        if match[0] == "{":
            stack.append(match.start())
        elif stack:
            pairs[stack.pop()] = match.end()
    items = []
    for match in RUST_ITEM.finditer(clean):
        opening = match.end()
        if opening not in pairs:
            continue
        kind, header = match.groups()
        name = compact(header if kind == "impl" else re.split(r"[\s(<:]", header)[0])
        parents = [name for start, end, name in items if start <= match.start() < end]
        qualified = (parents[-1] + "::" if parents else "") + kind + " " + name
        items.append((match.start(), pairs[opening], qualified))
    return clean, items


def rust_site(path: str, text: str, start: int, lint: str) -> str:
    """Key a diagnostic by its innermost named item; lines and bodies may change."""
    _, items = rust_items(path, text)
    containing = [name for a, b, name in items if a <= start < b]
    item = containing[-1] if containing else "module"
    return f"{path} | {item} | {lint} | {ITEM}"


# The nearest of these around a macro decides whether it runs at compile time:
# a `const` item or inline `const` block evaluates it, while a function or a
# closure body between it and any `const` runs it when called.
EVALUATED = {"const_item", "const_block"}
ENCLOSING = EVALUATED | {"function_item", "closure_expression"}


@lru_cache(maxsize=512)
def rust_tree(path: str, text: str) -> Node:
    return syntax_trees({path: text})[path]


def constant_context(path: str, text: str, start: int) -> bool:
    """Whether the byte offset start lies in code evaluated at compile time.

    An `assert!` there is the Rust form of the original's `static_assert`, not
    a runtime fatal path that the lint ratchet counts.
    """
    try:
        node = rust_tree(path, text).descendant_for_byte_range(start, start)
    except ValueError:  # A file the grammar cannot parse keeps its rows.
        return False
    while node is not None and node.type not in ENCLOSING:
        node = node.parent
    return node is not None and node.type in EVALUATED


def clippy_rows(raw: str, root: Path) -> dict[str, list[int]]:
    sites: dict[str, dict[tuple[str, int, int], int]] = defaultdict(dict)
    files: dict[str, tuple[bytes, str, bool]] = {}
    for line in raw.splitlines():
        message = json.loads(line)
        if message.get("reason") != "compiler-message":
            continue
        diagnostic = message["message"]
        lint = (diagnostic.get("code") or {}).get("code", "").removeprefix("clippy::")
        if lint not in CLIPPY:
            continue
        for span in diagnostic["spans"]:
            if not span["is_primary"]:
                continue
            path = span["file_name"]
            # A debug_assert*! also reports the std assert*! it expands to.
            if lint == "disallowed_macros" and path.startswith("/rustc/"):
                continue
            cached = files.get(path)
            if cached is None:
                if not path.startswith("rust/") or not (root / path).is_file():
                    raise ValueError(f"unclassified Clippy source: {path}")
                data = (root / path).read_bytes()
                cached = (data, data.decode(), data.isascii())
                files[path] = cached
            data, text, is_ascii = cached
            start, end = span["byte_start"], span["byte_end"]
            if lint == "disallowed_macros" and constant_context(path, text, start):
                continue
            # rustc byte offsets are UTF-8; lexer offsets are Unicode characters.
            a = start if is_ascii else len(data[:start].decode())
            key = rust_site(path, text, a, lint)
            match = re.search(r"\((\d+)/\d+\)", diagnostic["message"])
            sites[key][(path, start, end)] = int(match[1]) if match else 1
    return {key: sorted(rows.values()) for key, rows in sorted(sites.items())}


def clippy_errors(raw: str) -> list[str]:
    """Rendered error diagnostics from Cargo's JSON messages."""
    errors = []
    for line in raw.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line).get("message") or {}
        if message.get("level") == "error" and message.get("rendered"):
            errors.append(message["rendered"])
    return errors


def python_scopes(
    tree: ast.AST,
) -> tuple[frozenset[str], list[tuple[int, int, str]]]:
    """Every class/function qualified name and its line span in one O(N) walk."""
    names: set[str] = set()
    spans: list[tuple[int, int, str]] = []
    stack: list[tuple[ast.AST, tuple[tuple[int, str], ...]]] = [(tree, ())]
    while stack:
        node, enclosing = stack.pop()
        if isinstance(node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            enclosing = (*enclosing, (node.lineno, node.name))
            qualified = ".".join(name for _, name in sorted(enclosing))
            names.add(qualified)
            spans.append((node.lineno, node.end_lineno or node.lineno, qualified))
        for child in ast.iter_child_nodes(node):
            stack.append((child, enclosing))
    return frozenset(names), spans


def dump_debt(data: dict[str, object]) -> str:
    """Format debt JSON with sorted top-level keys and one line per site."""
    entries = []
    for key in sorted(data):
        value = data[key]
        if key == "sites" and isinstance(value, dict) and value:
            rows = ",\n".join(
                f"    {json.dumps(site)}: {json.dumps(value[site], sort_keys=True)}"
                for site in sorted(value)
            )
            entries.append(f'  "sites": {{\n{rows}\n  }}')
        else:
            entries.append(f"  {json.dumps(key)}: {json.dumps(value, sort_keys=True)}")
    return "{\n" + ",\n".join(entries) + "\n}\n" if entries else "{}\n"


def ruff_rows(raw: str, root: Path) -> dict[str, list[int]]:
    result: dict[str, list[int]] = defaultdict(list)
    scopes: dict[str, list[tuple[int, int, str]]] = {}
    for diagnostic in json.loads(raw):
        path = str(Path(diagnostic["filename"]).relative_to(root))
        spans = scopes.get(path)
        if spans is None:
            _, spans = python_scopes(ast.parse((root / path).read_text()))
            scopes[path] = spans
        row = diagnostic["location"]["row"]
        item = max(
            (name for start, end, name in spans if start <= row <= end),
            key=lambda name: name.count("."),
            default="",
        )
        message = diagnostic["message"]
        numbers = re.search(r"\((\d+)\s*>\s*\d+\)", message)
        if not numbers:
            raise ValueError(f"unmeasured Ruff diagnostic: {message}")
        key = f"{path} | {item} | {diagnostic['code']}"
        result[key].append(int(numbers[1]))
    return {key: sorted(values) for key, values in sorted(result.items())}


def collect(kind: str, root: Path) -> tuple[str, str]:
    if kind == "ruff":
        command = ["uvx", "--from", f"ruff=={VERSIONS[kind]}", "ruff"]
        version = subprocess.check_output([*command, "--version"], text=True).strip()
        run = subprocess.run(
            [
                *command,
                "check",
                "--no-cache",
                "--ignore-noqa",
                "--isolated",
                "--select",
                ",".join(RUFF),
                "--output-format",
                "json",
                "tools/",
            ],
            cwd=root,
            capture_output=True,
            text=True,
        )
    else:
        # The gate's own Clippy command, build directory and configuration
        # (`migration.py rust-checks`): after a gate run Cargo replays its
        # diagnostics here and checks nothing again.
        env = migration.environment()
        env["CARGO_TARGET_DIR"] = str(
            root / migration.CARGO_TARGET_DIR.relative_to(migration.ROOT)
        )
        env["CLIPPY_CONF_DIR"] = str(root / migration.CLIPPY_CONFIGURATION)
        version = subprocess.check_output(
            ["rustc", "--version"], env=env, text=True
        ).strip()
        run = subprocess.run(
            migration.clippy_command("--message-format=json"),
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
        )
        if run.returncode:
            raise ValueError(
                "Clippy reports errors, which `python3 tools/migration.py "
                "rust-checks` also fails on; fix them first:\n"
                + "".join(clippy_errors(run.stdout))
                + run.stderr[-4000:]
            )
        # Cargo's diagnostics do not say which unit, test or not, reported
        # them. Production macro sites come from the non-test library unit,
        # which the gate built too, so Cargo replays it (#891).
        library = subprocess.run(
            migration.clippy_command("--message-format=json", targets="--lib"),
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
            check=True,
        )
        run.stdout = "".join(
            line
            for output, production in ((run.stdout, False), (library.stdout, True))
            for line in output.splitlines(keepends=True)
            if any(code in line for code in PRODUCTION_CODES) == production
        )
    if VERSIONS[kind] not in version or run.returncode not in (
        (0, 1) if kind == "ruff" else (0,)
    ):
        raise ValueError(f"{kind} version/collection failed: {version}\n{run.stderr}")
    return run.stdout, version


def lint_of(key: str) -> list[str]:
    return key.split(" | ")[2:3]


def fits(values: list[int], limit: list[int]) -> bool:
    return not exceeds(values, limit)


def _git_blobs(revision: str, paths: set[str]) -> dict[str, str]:
    """Read many blobs at revision with one `git cat-file --batch` call."""
    if not paths:
        return {}
    ordered = sorted(paths)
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
        size = int(header.rsplit(" ", 1)[1])
        blobs[path] = raw[position : position + size].decode()
        position += size + 1  # trailing newline
    return blobs


_PREFETCHED: dict[tuple[str, str], str] = {}


@lru_cache(maxsize=4096)
def item_names(kind: str, path: str, revision: str | None) -> frozenset[str]:
    """Named items in a file at a revision, or in the working tree for None."""
    if revision is None:
        file = ROOT / path
        if not file.is_file():
            return frozenset()
        text = file.read_text()
    elif (revision, path) in _PREFETCHED:
        text = _PREFETCHED[(revision, path)]
    else:
        try:
            text = git("show", f"{revision}:{path}")
        except subprocess.CalledProcessError:
            return frozenset()
    if kind == "clippy":
        return frozenset(name for _, _, name in rust_items(path, text)[1])
    names, _ = python_scopes(ast.parse(text))
    return names


def item_exists(kind: str, key: str, revision: str | None) -> bool:
    """Whether a row's item exists; module-level rows always do."""
    path, item = key.split(" | ")[:2]
    return item in ("module", "") or item in item_names(kind, path, revision)


def paired_renames(
    kind: str, ledger: Ledger, taken: dict[str, str], base: str | None
) -> dict[str, str]:
    """Pair a renamed or moved item's base row with its head row.

    A pair needs evidence of a rename, not just a retired and a new
    diagnostic: the old item existed at base and is gone at head, and the new
    item did not exist at base. Rows pair one-to-one within the same lint,
    first by item name (a move), then within one file (a rename). The head row
    may not grow over the base row. Returns `new -> old`; declared carries in
    `taken` keep precedence, and anything else needs a declared carry.
    """
    if base is None:
        return {}
    pairs = dict(taken)
    scopes: tuple[Callable[[str], tuple[str, ...]], ...] = (
        lambda key: (*lint_of(key), *key.split(" | ")[1:2]),
        lambda key: (*lint_of(key), *key.split(" | ")[:1]),
    )
    for scope in scopes:
        olds: dict[tuple[str, ...], list[str]] = defaultdict(list)
        news: dict[tuple[str, ...], list[str]] = defaultdict(list)
        used = set(pairs.values())
        for key in ledger.before:
            if (
                key not in ledger.after
                and key not in used
                and item_exists(kind, key, base)
                and not item_exists(kind, key, None)
            ):
                olds[scope(key)].append(key)
        for key in ledger.after:
            if (
                key not in ledger.before
                and key not in pairs
                and not item_exists(kind, key, base)
            ):
                news[scope(key)].append(key)
        for group, added in news.items():
            retired = olds.get(group, [])
            if len(added) == len(retired) == 1 and ledger.fits(
                ledger.after[added[0]], ledger.before[retired[0]]
            ):
                pairs[added[0]] = retired[0]
    return {new: old for new, old in pairs.items() if new not in taken}


def reviewed_debt(
    kind: str,
    baseline: dict[str, list[int]],
    previous: dict[str, list[int]],
    rows: dict[str, list[int]] | None = None,
    base: str | None = None,
) -> dict[str, list[int]]:
    """Allowed head debt: base rows, renamed rows and reviewed lint contracts.

    A renamed row's allowance moves to its new key; the old key loses it, so
    one diagnostic never holds two allowances. A proposed lint exception
    awaiting its acceptance is allowed as pending review, except when EVENT is
    one where pending fails.
    """
    measured = baseline if rows is None else rows

    def grown(allowed: dict[str, list[int]]) -> dict[str, list[int]]:
        return {
            key: values
            for source in (baseline, measured)
            for key, values in source.items()
            if exceeds(values, allowed.get(key, []))
        }

    if not grown(previous):
        return previous
    ledger = Ledger(kind, previous, measured, lint_of, fits)
    author, proposals, comments, head = context(base or "HEAD")
    carried = checked_carries(proposals, ledger)
    renamed = paired_renames(kind, ledger, carried, base)
    allowed = dict(previous)
    for new, old in {**carried, **renamed}.items():
        allowed[new] = previous[old]
        print(f"carried: {old} -> {new}")
    for old in {**carried, **renamed}.values():
        allowed.pop(old, None)
    for site, values in grown(allowed).items():
        excepted = Excepted("lint", kind, site, previous.get(site, []), values)
        state, proposal = review_state(
            excepted.proposals(proposals), comments, author, head
        )
        if state == ACCEPTED:
            allowed[site] = values
            print(
                json.dumps(
                    {"accepted_at": head, "lint_exception": proposal}, sort_keys=True
                )
            )
        elif state == PENDING and pending_fails(EVENT):
            print(f"lint exception {site} lacks its reviewer's acceptance")
        elif state == PENDING:
            allowed[site] = values
            print(f"pending review: lint {site} awaits its reviewer's acceptance")
    paired = {**carried, **renamed}
    carry_hints(
        ledger,
        previous.keys() - measured.keys() - set(paired.values()),
        [key for key in measured if key not in previous and key not in paired],
    )
    return allowed


def rekeyed(sites: dict[str, list[int]], base: str) -> dict[str, list[int]]:
    """The merge base's rows under RUST_ITEM's keys. Before #1471 a longer word
    was read as a keyword and a name (`mode` as `mod e`, `r#mod =` as `mod =`),
    so a row keyed by such a word belongs to the item around it."""
    invented = {}
    for key in sites:
        item = key.split(" | ")[1]
        if found := re.fullmatch(
            r"(.+)::(mod|enum|trait|struct|impl|fn) (\w+|=)", item
        ):
            invented[key] = found
    texts = _git_blobs(base, {key.split(" | ")[0] for key in invented})
    rows: dict[str, list[int]] = defaultdict(list)
    for key, values in sites.items():
        path = key.split(" | ")[0]
        if (found := invented.get(key)) and path in texts:
            _, keyword, rest = found.groups()
            word = "r#mod" if rest == "=" else keyword + rest
            names = item_names("clippy", path, base)
            if found[0] not in names and re.search(rf"\b{word}\b", texts[path]):
                key = key.replace(found[0], found[1], 1)
        rows[key] = sorted(rows[key] + values)
    return dict(rows)


def debt_lints(revision: str) -> frozenset[str] | None:
    """The Clippy families the ratchet counted at a revision, or None."""
    try:
        source = git("show", f"{revision}:tools/migration.py")
    except subprocess.CalledProcessError:
        return None
    match = re.search(r"^CLIPPY_DEBT_LINTS = \(([^)]*)\)", source, re.M)
    return frozenset(re.findall(r'"(\w+)"', match[1])) if match else None


def merge_base(base_ref: str) -> str:
    """The base the change started from, not a base tip that moved since."""
    return stacked_base.gate_base(base_ref, run=git)


def check(
    kind: str,
    rows: dict[str, list[int]],
    recorded: dict[str, list[int]],
    previous: dict[str, list[int]],
    base: str | None,
) -> tuple[list[str], list[str]]:
    """Return growth errors in the measured and in the recorded debt.

    Base rows whose item no longer exists at base are stale and allow nothing
    new. The recorded file may keep stale or improved base rows unchanged, but
    not a renamed item's old row: a rename is recorded in the same change, and
    so is any allowed measured row larger than its recorded one.
    """
    if base is not None:
        needed = {
            key.split(" | ")[0]
            for key in previous
            if key.split(" | ")[1] not in ("module", "")
        }
        for path, text in _git_blobs(base, needed).items():
            _PREFETCHED[(base, path)] = text
    live = (
        previous
        if base is None
        else {key: v for key, v in previous.items() if item_exists(kind, key, base)}
    )
    changed = {key: v for key, v in recorded.items() if previous.get(key) != v}
    allowed = reviewed_debt(kind, changed, live, rows, base)
    renamed_from = live.keys() - allowed.keys()
    kept = {key: v for key, v in previous.items() if key not in renamed_from}
    measured = debt_errors(rows, {}, allowed)
    stored = debt_errors({}, recorded, {**kept, **allowed})
    for key in sorted(renamed_from & recorded.keys()):
        stored.append(f"rename not recorded: {key}; run with --write")
    # Allowed debt must be recorded too: a merged exception allows nothing (#1231).
    for key in sorted(rows):
        values, limit = rows[key], recorded.get(key, [])
        if fits(values, allowed.get(key, [])) and exceeds(values, limit):
            stored.append(
                f"debt not recorded: {key}: {sorted(values, reverse=True)} exceeds "
                f"recorded {sorted(limit, reverse=True)}; run with --write"
            )
    return measured, stored


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=VERSIONS)
    parser.add_argument("--base-ref", default="origin/rust-migration")
    parser.add_argument(
        "--initialize",
        action="store_true",
        help="explicit initial inventory; never used by CI",
    )
    parser.add_argument(
        "--write",
        action="store_true",
        help="record measured debt, renames included, when nothing grew",
    )
    parser.add_argument(
        "--input", type=Path, help="replay compiler JSON for diagnostic investigation"
    )
    parser.add_argument(
        "--event",
        default=default_event(),
        help="the CI event (default: GITHUB_EVENT_NAME, else pull_request);"
        " a lint exception pending review fails only in merge_group",
    )
    args = parser.parse_args()
    global EVENT
    EVENT = args.event
    kind = args.kind
    if ROOT == migration.ROOT:
        persist_masks(migration.COMMON_LOCAL / "growth-inputs")
    path = f"migration/{kind}-debt.json"
    raw, version = (
        # A replay does not say which version wrote it.
        (args.input.read_text(), json.loads((ROOT / path).read_text())["version"])
        if args.input
        else collect(kind, ROOT)
    )
    rows = clippy_rows(raw, ROOT) if kind == "clippy" else ruff_rows(raw, ROOT)
    if args.initialize:
        (ROOT / path).write_text(
            dump_debt(
                {
                    "schema": 1,
                    "version": version,
                    "inventory_head": git("rev-parse", "HEAD").strip(),
                    "sites": rows,
                }
            )
        )
        print(
            f"Initialized {kind}: {sum(map(len, rows.values()))} distinct diagnostics"
        )
        return 0
    families, parts = (CLIPPY, 4) if kind == "clippy" else (RUFF, 3)

    def collected(sites: dict[str, list[int]]) -> dict[str, list[int]]:
        malformed = [key for key in sites if len(key.split(" | ")) != parts]
        if malformed:
            raise SystemExit(f"malformed {path} keys: {malformed[:3]}")
        return {key: v for key, v in sites.items() if lint_of(key)[0] in families}

    recorded = json.loads((ROOT / path).read_text())
    base = merge_base(args.base_ref)
    tracked = git("ls-tree", "--name-only", base, path).strip()
    previous = json.loads(git("show", f"{base}:{path}")) if tracked else recorded
    counted = debt_lints(base) if kind == "clippy" else None
    if introduced := set(CLIPPY) - (counted if counted is not None else set(CLIPPY)):
        # A family this change adds to CLIPPY_DEBT_LINTS starts from its
        # recorded first inventory (#891); every other family keeps the merge
        # base's allowance.
        print(
            f"first inventory of {', '.join(sorted(introduced))}: recorded rows allowed"
        )
        first = {
            k: v for k, v in recorded["sites"].items() if lint_of(k)[0] in introduced
        }
        previous = {**previous, "sites": {**previous["sites"], **first}}
    measured, stored = check(
        kind,
        rows,
        collected(recorded["sites"]),
        rekeyed(collected(previous["sites"]), base)
        if kind == "clippy"
        else collected(previous["sites"]),
        base,
    )
    if args.write and not measured:
        recorded |= {"sites": rows, "version": version}
        (ROOT / path).write_text(dump_debt(recorded))
        print(f"recorded the measured debt in {path}")
        stored = []
    errors = measured + stored
    if recorded["version"] != version:
        errors.append(
            f"{path} records {recorded['version']}, not {version}; run with --write"
        )
    for error in errors:
        print(error)
    print(f"{kind}: {sum(map(len, rows.values()))} diagnostics; {len(errors)} errors")
    return int(bool(errors))


if __name__ == "__main__":
    run(main)
