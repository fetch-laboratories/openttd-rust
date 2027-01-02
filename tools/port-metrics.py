#!/usr/bin/env python3
"""Print the roadmap progress metric for the current branch.

Reports code lines (Pygments 2.19.2, excluding comments, blank and preprocessor
lines), then physical-line totals for comparison with historical metrics.
--whole-fork adds original/retired/remaining/glue by area, compiled C++ distance,
whole-fork and simulation shares, and Rust exports/service callback slots.
--functions [AREA ...] adds the remaining lines per file and top-level function.
Glue includes generated records; evidence_cpp adds other generated and tracked C++.
embedded_cpp counts C++ that tools keep outside C++ files (#736): Python string
constants, oracle recipe patches and sites that extract original bodies. It
stays outside the census and earns no retirement credit. A `*_SOURCE` string is
candidate_shared, compiled into the candidate as well (stations.adapter), and
joins candidate_cpp_upper_bound; a recipe patches only the pinned original and
is reference_only (#1221). `rust` splits into rust_code (`.rs`) and rust_text
(`.txt` oracle and notice data); the remainder is `.toml`.
This is a source/guard inventory, not full preprocessing or behavioral coverage.

Both guard forms are understood: `#ifdef WITH_RUST ... #else <original>
#endif` and `#ifndef WITH_RUST <original> #endif` (and the `defined()` forms).
"""

import argparse
import ast
import hashlib
import io
import json
import os
import re
import runpy
import subprocess
import tarfile
import tempfile
import time
from collections.abc import Callable, Iterable, Iterator, Sequence
from difflib import SequenceMatcher
from functools import lru_cache
from pathlib import Path, PurePosixPath
from typing import Any, NotRequired, TypedDict

import code_lines as code_lines_module
import commit_cache
import vcs
from code_lines import (
    RUST_EXPORT,
    Comment,
    String,
    code_lines,
    persist,
    tokens,
    without_comments,
)

ROOT = Path(__file__).resolve().parents[1]
METRIC_VERSION = 5
# Version 5 (#1221) adds embedded candidate C++ to the upper bound and no longer
# excludes a reference-only evidence file: a head before fbba823f7e recounts
# tools/migration/crypto-vectors.cpp inside the bound.
METRIC_SCOPE = (
    "src-and-records; tracked-outside-src-and-generated-nonrecord-evidence; "
    "upper-bound-includes-embedded-candidate-strings"
)
BASELINE = json.loads((ROOT / "migration/baseline.json").read_text())["commit"]
# World-state owners and their commands/accessors; excludes GUI, platform, vendor
# and generic support. Match complete family names, not arbitrary substrings.
SIMULATION_FAMILIES = frozenset(
    """aircraft airport animated_tile articulated_vehicles autoreplace base_consist
    base_station cargoaction cargomonitor cargopacket cargotype clear company depot
    disaster_vehicle economy effectvehicle engine genworld ground_vehicle group
    heightmap house industry industrytype landscape map newgrf_airport
    newgrf_airporttiles newgrf_canal newgrf_cargo newgrf_engine newgrf_generic
    newgrf_house newgrf_industries newgrf_industrytiles newgrf_object newgrf_railtype
    newgrf_roadstop newgrf_roadtype newgrf_station newgrf_storage newgrf_town
    newgrf_townname object openttd order pbs rail road roadstop roadveh ship signal slope
    station subsidy terraform tgp tile tilearea timetable town townname train tree
    tunnel tunnelbridge vehicle void water waypoint bridge command cheat goal story
    league signs misc_cmd vehiclelist elrail autoslope""".split()
)
DIRECTIVE = re.compile(r"^\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)")
POSITIVE = re.compile(r"^\s*(?:defined\s*\(?\s*WITH_RUST\s*\)?|WITH_RUST)\s*$")
NEGATIVE = re.compile(r"^\s*!\s*defined\s*\(?\s*WITH_RUST\s*\)?\s*$")


class AreaMetrics(TypedDict):
    original: int
    retired: int
    glue: int
    remaining: NotRequired[int]
    compiled: NotRequired[int]


class BoundaryMetrics(TypedDict):
    exports: int
    callback_slots: int


class FunctionRow(TypedDict):
    area: str
    path: str
    function: str
    line: int
    remaining: int
    facade: bool


class EvidenceRow(TypedDict):
    path: str
    lines: int
    dependency: str
    reason: str


class EvidenceMetrics(TypedDict):
    tracked: int
    generated: int
    candidate_shared: int
    unresolved: int
    total: int
    files: list[EvidenceRow]


class EmbeddedMetrics(TypedDict):
    strings: dict[str, int]
    recipes: dict[str, int]
    extraction_sites: dict[str, int]
    candidate_shared: int
    reference_only: int


class Metrics(TypedDict, total=False):
    evidence_cpp: EvidenceMetrics
    embedded_cpp: EmbeddedMetrics
    fork_cpp: int
    candidate_cpp_upper_bound: int
    rust: int
    rust_code: int
    rust_text: int
    tooling: int
    glue: int
    retired: int
    simulation: int
    net_glue: int
    glue_removed: int
    original_total: int
    whole_fork_retired: int
    whole_fork_percent: float
    simulation_retired: int
    simulation_total: int
    simulation_percent: float
    compiled_cpp: int
    compiled_percent: float
    areas: dict[str, AreaMetrics]
    totals: AreaMetrics
    boundary: BoundaryMetrics
    all_lines: "Metrics"
    functions: list[FunctionRow]


Hunk = tuple[int, int, int, int]
Guard = tuple[str | None, bool]


def git(*args: str) -> str:
    return vcs.git(*args, cwd=ROOT, errors="replace")


# Git's empty tree: as the attribute source it gives no path an attribute.
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


def diff(*args: str) -> str:
    """`git diff` reading nothing a cached result's key does not hold: no
    working-tree, user or system attributes file, no external diff or textconv
    and no diff environment (#1213). The clone's `info/attributes` is still
    read, so its bytes are in the key."""
    env = {
        name: value
        for name, value in os.environ.items()
        if name not in ("GIT_DIFF_OPTS", "GIT_EXTERNAL_DIFF")
    }
    return subprocess.check_output(
        [
            "git",
            f"--attr-source={EMPTY_TREE}",
            "-c",
            "core.attributesFile=/dev/null",
            # Git's default, so a clone's setting cannot turn a source binary.
            "-c",
            "core.bigFileThreshold=512m",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            *args,
        ],
        cwd=ROOT,
        env=env | {"GIT_ATTR_NOSYSTEM": "1"},
        text=True,
        errors="replace",
    )


def classify(text: str) -> list[str]:
    """Tag every line 'cpp' (only without WITH_RUST), 'rust' or 'common'."""
    return list(_classified(text))


@lru_cache(maxsize=None)
def _classified(text: str) -> tuple[str, ...]:
    stack: list[Guard] = []
    tags: list[str] = []
    # Split only on "\n", as git numbers lines, so tags line up with diff hunks.
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()
    for line in lines:
        match = DIRECTIVE.match(line)
        kind, rest = (
            (
                match.group(1),
                re.sub(r"/\*.*?\*/", " ", match.group(2)).split("//")[0].strip(),
            )
            if match
            else (None, "")
        )
        if kind in ("if", "ifdef", "ifndef"):
            if (kind == "ifdef" and rest == "WITH_RUST") or (
                kind == "if" and POSITIVE.match(rest)
            ):
                frame = "rust"
            elif (kind == "ifndef" and rest == "WITH_RUST") or (
                kind == "if" and NEGATIVE.match(rest)
            ):
                frame = "cpp"
            else:
                frame = None
            stack.append((frame, False))
            tags.append("rust" if frame else state(stack[:-1]))
            continue
        if kind in ("elif", "else") and stack:
            frame, switched = stack[-1]
            tags.append("rust" if frame else state(stack[:-1]))
            if frame and not switched:
                # Every later branch of a WITH_RUST conditional is the other side.
                stack[-1] = ("cpp" if frame == "rust" else "rust", True)
            continue
        if kind == "endif" and stack:
            frame, _ = stack.pop()
            tags.append("rust" if frame else state(stack))
            continue
        tags.append(state(stack))
    return tuple(tags)


def state(stack: list[Guard]) -> str:
    frames = [frame for frame, _ in stack]
    if "cpp" in frames:
        return "cpp"
    return "rust" if "rust" in frames else "common"


# File texts by full commit and path, read ahead by read_ahead().
_TEXTS: dict[tuple[str, str], str] = {}
COMMIT = re.compile(r"[0-9a-f]{40}")


def read_ahead(rev: str, paths: Iterable[str]) -> None:
    """Read files at a commit with one Git process, for show() to return.

    A `git show` a file was most of this metric's time: thousands of processes.
    Only a full commit hash is kept, since any other name can move.
    """
    if not COMMIT.fullmatch(rev):
        return
    wanted = [path for path in dict.fromkeys(paths) if (rev, path) not in _TEXTS]
    # `cat-file --batch` reads one name a line.
    texts = vcs.blobs(
        rev, [path for path in wanted if "\n" not in path], cwd=ROOT, errors="replace"
    )
    for path, text in texts.items():
        # As show() reads text: subprocess translates line ends.
        _TEXTS[rev, path] = text.replace("\r\n", "\n").replace("\r", "\n")


def show(rev: str, path: str) -> str:
    text = _TEXTS.get((rev, path))
    return _show(rev, path) if text is None else text


@lru_cache(maxsize=512)
def _show(rev: str, path: str) -> str:
    result = subprocess.run(
        ["git", "show", f"{rev}:{path}"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        errors="replace",
    )
    return result.stdout if result.returncode == 0 else ""


def hunks(
    base: str, head: str, old: str, new: str, renames: bool = True
) -> Iterator[Hunk]:
    """Yield (old start, old count, new start, new count) of a zero-context diff.

    The minimal diff: the default algorithm's alignment of a heavily edited
    file is not minimal and moves when the file is edited, which would move
    retired and glue while no original line changes. `renames` as in changes().
    """
    for line in diff(
        "-U0",
        "-M" if renames else "--no-renames",
        "--diff-algorithm=minimal",
        base,
        head,
        "--",
        *dict.fromkeys((old, new)),
    ).splitlines():
        hunk = re.match(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
        if hunk:
            a, b, c, d = (
                int(value) if value is not None else 1 for value in hunk.groups()
            )
            yield a, b, c, d


FileHunks = dict[tuple[str, str], list[Hunk]]


def tree_hunks(base: str, head: str, renames: bool = True) -> FileHunks:
    """hunks() of every changed file, by (old path, new path), from one diff.

    Empty when the patch does not hold exactly one section a changed file, as
    for a file that became a symlink; file_hunks() then asks for each file.
    """
    pairs = [(old, new) for _, old, new in changes(base, head, renames)]
    patch = diff(
        "-U0",
        "-M" if renames else "--no-renames",
        "--diff-algorithm=minimal",
        base,
        head,
    )
    # Every line of a file's content is prefixed, so only a header starts so.
    sections = re.split(r"(?m)^diff --git ", patch)[1:]
    if len(sections) != len(pairs):
        return {}
    return {
        pair: [
            (int(a), int(b or 1), int(c), int(d or 1))
            for a, b, c, d in HUNK.findall(section)
        ]
        for pair, section in zip(pairs, sections, strict=True)
    }


HUNK = re.compile(r"(?m)^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def file_hunks(
    found: FileHunks, base: str, head: str, pair: tuple[str, str], renames: bool = True
) -> list[Hunk]:
    """One file's hunks out of tree_hunks(), or its own diff when they lack it."""
    known = found.get(pair)
    return list(hunks(base, head, *pair, renames)) if known is None else known


def added_lines(changes: Sequence[Hunk]) -> list[int]:
    """Return 1-based new-side line numbers added by the hunks."""
    return [n for _, _, start, count in changes for n in range(start, start + count)]


def surviving(changes: Sequence[Hunk], length: int) -> dict[int, int]:
    """Map each unchanged old-side line number to its new-side line number."""
    mapping: dict[int, int] = {}
    kept = 1  # The first old-side line that no hunk so far accounts for.
    shift = 0
    # Git lists a file's hunks in order, and they do not overlap. A file that
    # became a link has two sections, and the second starts at line 0 again.
    for old_start, old_count, _new_start, new_count in changes:
        # A hunk that removes nothing adds its lines after old_start.
        first = old_start if old_count else old_start + 1
        mapping.update((n, n + shift) for n in range(kept, min(first, length + 1)))
        kept = max(kept, first + old_count)
        shift += new_count - old_count
    mapping.update((n, n + shift) for n in range(kept, length + 1))
    return mapping


def changes(
    base: str, head: str, renames: bool = True
) -> Iterator[tuple[str, str, str]]:
    """Yield (status, old path, new path), NUL-safe, with renames paired if asked.

    A comparison against the pin passes renames=False: Git pairs a deleted
    original with whichever unrelated fork file shares its licence header, so
    a path's counts would depend on every other file added at that revision.
    """
    rename = "-M" if renames else "--no-renames"
    fields = diff("--name-status", "-z", rename, base, head).split("\0")
    i = 0
    while i < len(fields) - 1:
        status = fields[i]
        if status[0] in "RC":
            yield status[0], fields[i + 1], fields[i + 2]
            i += 3
        else:
            yield status[0], fields[i + 1], fields[i + 1]
            i += 2


def simulation_source(path: str) -> bool:
    """The single source inventory for the whole-fork simulation denominator."""
    name = Path(path).stem
    return "gui" not in name.split("_") and (
        path.startswith(("src/linkgraph/", "src/pathfinder/"))
        or path
        in {
            "src/timer/timer_game_calendar.cpp",
            "src/timer/timer_game_calendar.h",
            "src/timer/timer_game_economy.cpp",
            "src/timer/timer_game_economy.h",
            "src/timer/timer_game_common.cpp",
            "src/timer/timer_game_common.h",
        }
        or (
            path.startswith("src/")
            and path.count("/") == 1
            and any(
                name == family or name.startswith(family + "_")
                for family in SIMULATION_FAMILIES
            )
        )
    )


SOURCES = (".cpp", ".h", ".hpp", ".inc", ".c", ".cc", ".mm")
AREAS = (
    "Simulation logic",
    "Simulation storage",
    "NewGRF",
    "Save/load",
    "Script API",
    "Network",
    "Support",
    "Graphics and viewport",
    "GUI",
    "Platform",
    "Data tables",
    "Vendored",
    "Upstream tests",
    "Boundary layer",
)


def area(path: str) -> str:
    """Disjoint source inventory; directory-specific areas precede owner families."""
    name = Path(path).stem
    for prefix, label in (
        ("src/rust/", "Boundary layer"),
        ("src/3rdparty/", "Vendored"),
        ("src/tests/", "Upstream tests"),
        ("src/table/", "Data tables"),
        ("src/saveload/", "Save/load"),
        ("src/script/", "Script API"),
        ("src/network/", "Network"),
    ):
        if path.startswith(prefix):
            return label
    if (
        "gui" in name.split("_")
        or path.startswith("src/widgets/")
        or name.startswith(("widget", "window", "querystring"))
    ):
        return "GUI"
    if path.startswith(
        tuple("src/" + p + "/" for p in ("os", "video", "music", "sound", "driver"))
    ):
        return "Platform"
    if path.startswith(("src/ai/", "src/game/")):
        return "Script API"
    if name in {"driver", "crashlog"}:
        return "Platform"
    if simulation_source(path):
        return (
            "Simulation storage"
            if path.endswith((".h", ".hpp")) or name == "map" or name.endswith("_map")
            else "Simulation logic"
        )
    if name.startswith("newgrf"):
        return "NewGRF"
    if name.startswith(
        (
            "gfx",
            "viewport",
            "sprite",
            "palette",
            "blitter",
            "zoom",
            "fontcache",
            "screenshot",
        )
    ) or path.startswith(("src/blitter/", "src/fontcache/")):
        return "Graphics and viewport"
    return "Support"


def boundary(head: str) -> BoundaryMetrics:
    exports = slots = 0
    paths = git("ls-tree", "-r", "--name-only", head, "rust/").splitlines()
    read_ahead(head, (path for path in paths if path.endswith(".rs")))
    for path in paths:
        if not path.endswith(".rs"):
            continue
        text = without_comments(show(head, path), path, strings=True)
        exports += len(RUST_EXPORT.findall(text))
        # Function-pointer fields in boundary records, including private fields,
        # nested services and Option callbacks; function parameters don't count.
        for body in re.findall(r"\bstruct\s+\w+\s*\{([^{}]*)\}", text, re.S):
            slots += len(
                re.findall(
                    r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?\w+\s*:\s*"
                    r'(?:Option\s*<\s*)?(?:unsafe\s+)?extern\s+"C"\s+fn\s*\(',
                    body,
                )
            )
    return dict(exports=exports, callback_slots=slots)


_EXPANDED: dict[str, str] = {}
_BOUNDARY_IDENTITIES: dict[str, dict[str, set[str]]] = {}


# Paths Cargo and openttd-kernels/build.rs read when macro-expanding Rust (#1798).
RUST_ARCHIVE_PATHS = (
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    "rust",
    "src/lang/english.txt",
    "src/table/settings",
    "src/widgets",
)
KERNELS_KEY_PATHS = (
    "rust/openttd-kernels",
    "rust/openttd-core",
    "rust/openttd-crypto",
    "rust/openttd-strgen",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "src/lang/english.txt",
    "src/table/settings",
    "src/widgets",
)


def _existing_tree_paths(revision: str, candidates: Sequence[str]) -> list[str]:
    """Subpaths of `candidates` that exist in `revision`'s tree."""
    return [
        path
        for path in candidates
        if subprocess.run(
            ["git", "cat-file", "-e", f"{revision}:{path}"],
            cwd=ROOT,
            capture_output=True,
            check=False,
        ).returncode
        == 0
    ]


def _prune_stale_files(
    resolved_dest: Path, wanted: set[Path], changed_dirs: set[Path]
) -> None:
    for path in sorted(resolved_dest.rglob("*"), reverse=True):
        if path.is_file() or path.is_symlink():
            if path not in wanted:
                changed_dirs.add(path.parent)
                path.unlink()
        elif path.is_dir() and not any(path.iterdir()):
            path.rmdir()


def _touch_watched_dirs(
    resolved_dest: Path, changed_dirs: set[Path], now: float
) -> None:
    # `openttd-kernels/build.rs` emits `cargo:rerun-if-changed=src` (and settings/widgets).
    for watched in (
        resolved_dest / "rust/openttd-kernels/src",
        resolved_dest / "src/table/settings",
        resolved_dest / "src/widgets",
    ):
        if watched.is_dir() and any(
            d == watched or d.is_relative_to(watched) for d in changed_dirs
        ):
            stamp = max(now, watched.stat().st_mtime + 1.0)
            os.utime(watched, (stamp, stamp), follow_symlinks=False)


def extract(archive: bytes, destination: Path) -> None:
    """Sync a `git archive` into a stable directory without rewriting unchanged files.

    Keeping a stable path and preserving unchanged mtimes lets Cargo reuse
    compiled workspace dependencies (`openttd-core`, `openttd-crypto`,
    `openttd-strgen`, and incremental `openttd-kernels`) across revisions (#1798).
    Any file whose bytes change gets a strictly newer mtime so moving backward
    to an older commit still invalidates Cargo and `build.rs`.
    """
    destination.mkdir(parents=True, exist_ok=True)
    resolved_dest = destination.resolve()
    wanted: set[Path] = set()
    changed_dirs: set[Path] = set()
    now = time.time()
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        for member in tar.getmembers():
            if not member.isfile():
                continue
            target = (resolved_dest / member.name).resolve()
            if not target.is_relative_to(resolved_dest):
                continue
            wanted.add(target)
            extracted = tar.extractfile(member)
            data = extracted.read() if extracted is not None else b""
            if target.is_file() and target.read_bytes() == data:
                continue
            prev_mtime = target.stat().st_mtime if target.exists() else 0.0
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
            stamp = max(now, prev_mtime + 1.0)
            os.utime(target, (stamp, stamp), follow_symlinks=False)
            changed_dirs.add(target.parent)
    _prune_stale_files(resolved_dest, wanted, changed_dirs)
    _touch_watched_dirs(resolved_dest, changed_dirs, now)


def _write_cache(path: Path, text: str) -> None:
    temporary = path.with_name(f"{path.name}.{os.getpid()}")
    temporary.write_text(text)
    os.replace(temporary, path)


def expanded_rust(revision: str) -> str:
    """Use the pinned compiler to expand macros, including test-only syntax.

    -Zunpretty needs RUSTC_BOOTSTRAP but does not compile/link game behavior.
    Snapshots sync into a stable worktree-local directory (never another Git
    checkout) so Cargo reuses unchanged crates across revisions (#1798).
    """
    from validation_execution import file_lock

    import migration

    key_paths = _existing_tree_paths(
        revision,
        (
            "rust",
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "src/lang/english.txt",
            "src/table/settings",
            "src/widgets",
        ),
    )
    key = git("rev-parse", *(f"{revision}:{path}" for path in key_paths))
    if key in _EXPANDED:
        return _EXPANDED[key]
    output = (
        migration.COMMON_LOCAL / "growth-inputs"
        if ROOT == migration.ROOT
        else ROOT / ".local/growth-inputs"
    )
    output.mkdir(parents=True, exist_ok=True)
    tool_text = Path(__file__).read_text()
    cache = output / (hashlib.sha256((key + tool_text).encode()).hexdigest() + ".rs")
    if cache.is_file():
        text = cache.read_text()
        _EXPANDED[key] = text
        return text

    k_paths = _existing_tree_paths(revision, KERNELS_KEY_PATHS)
    k_key = git("rev-parse", *(f"{revision}:{path}" for path in k_paths))
    k_cache = output / (
        hashlib.sha256(("kernels:" + k_key + tool_text).encode()).hexdigest() + ".rs"
    )
    has_gui = bool(show(revision, "rust/openttd-gui/Cargo.toml"))
    kernels_text = k_cache.read_text() if k_cache.is_file() else None

    archive_paths = _existing_tree_paths(revision, RUST_ARCHIVE_PATHS)
    archive = subprocess.check_output(
        ["git", "archive", revision, "--", *archive_paths], cwd=ROOT
    )
    source = ROOT / "build-rust/cargo-growth-src"
    lock_path = ROOT / "build-rust/cargo-growth.lock"
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with file_lock(lock_path, label="growth expansion"):
        extract(archive, source)
        env = migration.environment()
        env["CARGO_TARGET_DIR"] = str(ROOT / "build-rust/cargo-growth")
        env["RUSTC_BOOTSTRAP"] = "1"
        if os.environ.get("OPENTTD_PREFLIGHT_BASE") and "CARGO_BUILD_JOBS" not in env:
            env["CARGO_BUILD_JOBS"] = "2"

        def expand(crate: str, profile: str) -> str:
            return subprocess.check_output(
                [
                    *("cargo", "rustc", "-p", crate, "--lib", "--profile", profile),
                    *("--locked", "--", "-Zunpretty=expanded"),
                ],
                cwd=source,
                env=env,
                text=True,
            )

        if kernels_text is None:
            # The test profile builds with cfg(test) and the dev-dependencies test
            # modules import, such as openttd-strgen.
            kernels_text = expand("openttd-kernels", "test")
            _write_cache(k_cache, kernels_text)
        expanded = kernels_text
        if has_gui and (source / "rust/openttd-gui/Cargo.toml").is_file():
            # Its test profile would compile the core as a library first; no
            # export stands in its tests.
            windows = expand("openttd-gui", "check")
            expanded += f"\nmod openttd_gui {{\n{windows}\n}}\n"

    _write_cache(cache, expanded)
    _EXPANDED[key] = expanded
    return expanded


def keep_code_lines() -> None:
    """Share code-line and commit results between runs and worktrees of this clone."""
    import migration

    commit_cache.enable()
    persist(migration.COMMON_LOCAL / "growth-inputs")


def boundary_identities(head: str) -> dict[str, set[str]]:
    """Exports and callback slots at head, from the expanded crate when it has one."""
    from rust_syntax import boundary_ids

    if show(head, "rust/openttd-kernels/Cargo.toml"):
        key = git(
            "rev-parse",
            *[
                f"{head}:{path}"
                for path in ("rust", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
            ],
        )
        if key not in _BOUNDARY_IDENTITIES:
            _BOUNDARY_IDENTITIES[key] = boundary_ids(
                {"rust/expanded.rs": expanded_rust(head)}, expanded=True
            )
        return _BOUNDARY_IDENTITIES[key]
    files = {
        path: show(head, path)
        for path in git("ls-tree", "-r", "--name-only", head, "rust/").splitlines()
        if path.endswith(".rs")
    }
    return boundary_ids(files)


def _test_glue_lines(base: str, head: str) -> dict[str, int]:
    """Added compiled glue lines per `src/tests/` source between base and head."""
    glue: dict[str, int] = {}
    for status, old, new in changes(base, head, renames=False):
        if not new.startswith("src/tests/") or not new.endswith(SOURCES):
            continue
        if status == "D":
            continue
        after = show(head, new)
        after_code = code_lines(after, new)
        numbers = added_lines(list(hunks(base, head, old, new, renames=False)))
        head_tags = classify(after)
        glue[new] = len(
            {n for n in numbers if n in after_code and head_tags[n - 1] != "cpp"}
        )
    return glue


def growth_inventory(head: str) -> dict[str, dict[str, int]]:
    """Independent cleanup counters, sharing this metric's code-line semantics.

    The AST inventory closes aliases/unprefixed exports; boundary() remains the
    historical syntactic series and is reported separately by the caller.
    """
    identities = boundary_identities(head)
    evidence = evidence_cpp(head)
    result = {
        "tools_cpp": {
            row["path"]: row["lines"]
            for row in evidence["files"]
            if row["path"].startswith("tools/")
        },
        "tests_cpp": _test_glue_lines(BASELINE, head),
        "exports": dict.fromkeys(sorted(identities["exports"]), 1),
        "callback_slots": dict.fromkeys(sorted(identities["callback_slots"]), 1),
        "generated_records": {
            name: len(code_lines(text, name))
            for name, text in generated_records(head).items()
        },
        "outside_cpp": {
            row["path"]: row["lines"]
            for row in evidence["files"]
            if not row["path"].startswith("tools/")
        },
    }
    return result


def count_added(result: Metrics, path: str, lines: int) -> None:
    """Count lines added to a file under rust/ or tools/: `rust` also splits
    into its `.rs` code and `.txt` oracle text (#1221)."""
    if not path.startswith("rust/"):
        result["tooling"] += lines
        return
    result["rust"] += lines
    if path.endswith(".rs"):
        result["rust_code"] += lines
    elif path.endswith(".txt"):
        result["rust_text"] += lines


def source_metrics(
    base: str,
    head: str = "HEAD",
    glue_lines: dict[str, set[int]] | None = None,
    all_lines: bool = False,
    areas: dict[str, AreaMetrics] | None = None,
    retired_lines: dict[str, set[int]] | None = None,
) -> Metrics:
    """Raw diff counts; optionally collect compiled added and retired lines.

    A comparison against the pin pairs no renames (changes()); a PR's own
    step does, so a true rename there keeps its lines.
    """
    renames = base != BASELINE
    result: Metrics = {
        "rust": 0,
        "rust_code": 0,
        "rust_text": 0,
        "tooling": 0,
        "glue": 0,
        "retired": 0,
        "simulation": 0,
    }
    sources = SOURCES
    changed = list(changes(base, head, renames))
    read_ahead(base, (old for status, old, _ in changed if status != "A"))
    read_ahead(head, (new for status, _, new in changed if status != "D"))
    found = tree_hunks(base, head, renames)
    for status, old, new in changed:
        if not new.startswith(("rust/", "tools/")) and not (
            (old.startswith("src/") or new.startswith("src/")) and new.endswith(sources)
        ):
            continue
        before, after = (
            ("" if status == "A" else show(base, old)),
            ("" if status == "D" else show(head, new)),
        )
        before_code = (
            set(range(1, len(classify(before)) + 1))
            if all_lines
            else code_lines(before, old)
        )
        after_code = (
            set(range(1, len(classify(after)) + 1))
            if all_lines
            else code_lines(after, new)
        )
        diff = (
            [] if status == "D" else file_hunks(found, base, head, (old, new), renames)
        )
        # Lines of `new` that do not come from `old` (all of them for an added file).
        numbers = added_lines(diff)
        if new.startswith(("rust/", "tools/")) and status != "D":
            count_added(result, new, len(set(numbers) & after_code))
        if not (old.startswith("src/") or new.startswith("src/")) or not new.endswith(
            sources
        ):
            continue
        head_tags, base_tags = classify(after), classify(before)
        kept = {} if status == "D" else surviving(diff, len(base_tags))
        # Original lines compiled with WITH_RUST that are now removed or C++-only.
        gone = {
            n
            for n, tag in enumerate(base_tags, 1)
            if n in before_code
            and tag == "common"
            and (n not in kept or head_tags[kept[n] - 1] == "cpp")
        }
        retired = len(gone)
        if retired_lines is not None:
            retired_lines.setdefault(old, set()).update(gone)
        result["retired"] += retired
        if simulation_source(old):
            result["simulation"] += retired
        if areas is not None:
            areas[area(old)]["retired"] += retired
        if status == "D":
            continue
        added_glue = {
            n for n in numbers if n in after_code and head_tags[n - 1] != "cpp"
        }
        result["glue"] += len(added_glue)
        if areas is not None:
            areas[area(new)]["glue"] += len(added_glue)
        if glue_lines is not None:
            glue_lines[new] = added_glue
    return result


# Generated declarations are compiled glue in the boundary layer's area.
GENERATED_AREA = "Boundary layer"


@lru_cache(maxsize=8)
def generated_fragments(rev: str) -> dict[str, str]:
    """Run the revision's generator with its tracked inputs, never build output."""
    required = ["rust/openttd-kernels/src", "tools/generate-abi.py"]
    optional = ["rust", "src/rust", "tools/migration/windows-abi"]
    listed = git("ls-tree", "--name-only", rev, "--", *required, *optional).splitlines()
    if not set(required) <= set(listed):
        return {}
    if "rust" in listed:
        listed = [path for path in listed if path != "rust/openttd-kernels/src"]
    archive = subprocess.check_output(["git", "archive", rev, "--", *listed], cwd=ROOT)
    with tempfile.TemporaryDirectory() as directory:
        with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
            tar.extractall(directory, filter="data")
        generator = runpy.run_path(str(Path(directory) / "tools/generate-abi.py"))
        return generator["generate"](Path(directory))


def generated_records(rev: str) -> dict[str, str]:
    """Record and service-table declarations belong only to the historical src/area series."""
    return {
        name: text
        for name, text in generated_fragments(rev).items()
        if name.startswith(("abi-record-", "abi-table-"))
    }


def evidence_cpp(head: str, all_lines: bool = False) -> EvidenceMetrics:
    """Count source identities once; unresolved dependencies stay in the upper bound."""
    rows: list[EvidenceRow] = []
    paths = [
        path
        for path in git("ls-tree", "-r", "--name-only", head).splitlines()
        if not path.startswith("src/") and path.endswith(SOURCES)
    ]
    blobs = vcs.blobs(head, paths, cwd=ROOT, errors="replace")
    for path in paths:
        text = blobs.get(path, "")
        dependency, reason = (
            "unresolved",
            "Conservatively included in candidate distance; dependency not established",
        )
        if re.search(
            r"\b(?:openttd_rust_\w+|WITH_RUST)\b",
            without_comments(text, path, strings=True),
        ):
            dependency, reason = (
                "candidate_shared",
                "Source directly uses Rust linkage or the dual-build define",
            )
        rows.append(
            EvidenceRow(
                path=path,
                lines=len(classify(text)) if all_lines else len(code_lines(text, path)),
                dependency=dependency,
                reason=reason,
            )
        )
    tracked = sum(row["lines"] for row in rows)
    for name, text in generated_fragments(head).items():
        if name.startswith(("abi-record-", "abi-table-")) or not name.endswith(SOURCES):
            continue
        rows.append(
            EvidenceRow(
                path="generated/" + name,
                lines=len(classify(text)) if all_lines else len(code_lines(text, name)),
                dependency="candidate_shared",
                reason="Generated ABI checks consumed by candidate native tests",
            )
        )
    total = sum(row["lines"] for row in rows)
    return EvidenceMetrics(
        tracked=tracked,
        generated=total - tracked,
        total=total,
        files=rows,
        candidate_shared=sum(
            row["lines"] for row in rows if row["dependency"] == "candidate_shared"
        ),
        unresolved=sum(
            row["lines"] for row in rows if row["dependency"] == "unresolved"
        ),
    )


def embedded_cpp(head: str, all_lines: bool = False) -> EmbeddedMetrics:
    """C++ held in tool files that are not C++ sources, by file."""

    def lines(text: str) -> int:
        return len(classify(text)) if all_lines else len(code_lines(text, "x.cpp"))

    result: EmbeddedMetrics = {
        "strings": {},
        "recipes": {},
        "extraction_sites": {},
        "candidate_shared": 0,
        "reference_only": 0,
    }
    paths = git("ls-tree", "-r", "--name-only", head, "tools/").splitlines()
    read_ahead(head, (path for path in paths if path.endswith((".patch", ".py"))))
    for path in paths:
        if path.startswith("tools/oracle-recipes/") and path.endswith(".patch"):
            added = [
                line[1:]
                for line in show(head, path).splitlines()
                if line.startswith("+") and not line.startswith("+++")
            ]
            result["recipes"][path] = lines("\n".join(added) + "\n")
        if not path.endswith(".py") or PurePosixPath(path).name.startswith("test-"):
            continue
        text = show(head, path)
        for node in ast.parse(text).body:
            if (
                isinstance(node, ast.Assign)
                and isinstance(node.value, ast.Constant)
                and isinstance(node.value.value, str)
                and any(
                    isinstance(t, ast.Name) and t.id.endswith("_SOURCE")
                    for t in node.targets
                )
            ):
                name = next(t.id for t in node.targets if isinstance(t, ast.Name))
                result["strings"][f"{path}:{name}"] = lines(node.value.value)
        if sites := len(re.findall(r"\bprobe\.body\(", text)):
            result["extraction_sites"][path] = sites
    # By kind, the conservative side of an upper bound: a `*_SOURCE` string may be
    # compiled into the candidate; a recipe patches only the pinned original.
    result["candidate_shared"] = sum(result["strings"].values())
    result["reference_only"] = sum(result["recipes"].values())
    return result


def generated_glue(rev: str, all_lines: bool = False) -> int:
    """Lines of generated C++ record declarations, including unchanged headers."""
    return sum(
        len(classify(text)) if all_lines else len(code_lines(text, name))
        for name, text in generated_records(rev).items()
    )


def generated_glue_changes(base: str, head: str, all_lines: bool) -> tuple[int, int]:
    """Count both sides of generated declaration edits, even when net size is zero."""
    before, after = generated_records(base), generated_records(head)
    added = removed = 0
    for name in before.keys() | after.keys():
        old, new = before.get(name, ""), after.get(name, "")
        old_lines = (
            set(range(1, len(classify(old)) + 1))
            if all_lines
            else code_lines(old, name)
        )
        new_lines = (
            set(range(1, len(classify(new)) + 1))
            if all_lines
            else code_lines(new, name)
        )
        retained = sum(
            a + n + 1 in old_lines and b + n + 1 in new_lines
            for a, b, size in SequenceMatcher(
                None, old.splitlines(), new.splitlines(), autojunk=False
            ).get_matching_blocks()
            for n in range(size)
        )
        added += len(new_lines) - retained
        removed += len(old_lines) - retained
    return added, removed


def metrics(
    base: str,
    head: str = "HEAD",
    whole_fork: bool = False,
    all_lines: bool = False,
    retired_lines: dict[str, set[int]] | None = None,
) -> Metrics:
    result = source_metrics(base, head, all_lines=all_lines)
    before_glue: dict[str, set[int]] = {}
    after_glue: dict[str, set[int]] = {}
    before = source_metrics(BASELINE, base, before_glue, all_lines=all_lines)
    areas: dict[str, AreaMetrics] = {
        name: dict(original=0, retired=0, glue=0) for name in AREAS
    }
    after = source_metrics(BASELINE, head, after_glue, all_lines, areas, retired_lines)
    generated_before = generated_glue(base, all_lines)
    generated_after = generated_glue(head, all_lines)
    after["glue"] += generated_after
    areas[GENERATED_AREA]["glue"] += generated_after
    result["retired"] = after["retired"] - before["retired"]
    result["net_glue"] = after["glue"] - before["glue"] - generated_before
    result["glue"], result["glue_removed"] = generated_glue_changes(
        base, head, all_lines
    )
    # Compare fork line identities, excluding restored original lines and
    # including unchanged fork lines whose WITH_RUST compilation state changes.
    found = tree_hunks(base, head)
    for status, old, new in changes(base, head):
        old_lines, new_lines = before_glue.get(old, set()), after_glue.get(new, set())
        if not old_lines and not new_lines:
            continue
        kept = (
            {}
            if status in ("A", "D")
            else surviving(
                file_hunks(found, base, head, (old, new)),
                len(classify(show(base, old))),
            )
        )
        retained = {kept[n] for n in old_lines if n in kept and kept[n] in new_lines}
        result["glue"] += len(new_lines - retained)
        result["glue_removed"] += len(old_lines) - len(retained)
    result.pop("simulation")
    if whole_fork:
        paths = git("ls-tree", "-r", "--name-only", BASELINE, "src/").splitlines()
        read_ahead(BASELINE, (path for path in paths if path.endswith(SOURCES)))
        total = simulation_total = 0
        for path in paths:
            if not path.endswith(SOURCES):
                continue
            text = show(BASELINE, path)
            count = len(classify(text)) if all_lines else len(code_lines(text, path))
            areas[area(path)]["original"] += count
            total += count
            if simulation_source(path):
                simulation_total += count
        for row in areas.values():
            row["remaining"] = row["original"] - row["retired"]
            row["compiled"] = row["remaining"] + row["glue"]
        compiled = sum(row["compiled"] for row in areas.values())
        evidence = evidence_cpp(head, all_lines)
        embedded = embedded_cpp(head, all_lines)
        result.update(
            evidence_cpp=evidence,
            embedded_cpp=embedded,
            fork_cpp=compiled + evidence["total"],
            candidate_cpp_upper_bound=compiled
            + evidence["total"]
            + embedded["candidate_shared"],
            original_total=total,
            whole_fork_retired=after["retired"],
            whole_fork_percent=100 * after["retired"] / total if total else 0,
            simulation_retired=after["simulation"],
            simulation_total=simulation_total,
            simulation_percent=100 * after["simulation"] / simulation_total
            if simulation_total
            else 0,
            compiled_cpp=compiled,
            compiled_percent=100 * compiled / total if total else 0,
            areas=areas,
            totals=dict(
                original=total,
                retired=after["retired"],
                remaining=total - after["retired"],
                glue=after["glue"],
                compiled=compiled,
            ),
            boundary=boundary(head),
        )
    return result


def spans(text: str, path: str) -> list[tuple[str, int, int, int]]:
    """Heuristic top-level functions: (name, first, opening brace, last line)."""
    masked = "".join(
        re.sub(r"[^\n]", " ", value) if kind in Comment or kind in String else value
        for kind, value in tokens(text, path)
    )
    found: list[tuple[str, int, int, int]] = []
    header, start, opened, inner, init, kind = "", 0, 0, 0, 0, ""
    for n, line in enumerate(masked.split("\n"), 1):
        if (
            not inner
            and not init
            and line.strip() in ("public:", "protected:", "private:")
        ):
            header = ""
            continue
        if not inner and not init and not line.strip():
            header = ""  # Blank, comment or directive lines end a header.
        for ch in line:
            if inner:
                inner += {"{": 1, "}": -1}.get(ch, 0)
                if not inner and kind:
                    found.append((kind, start, opened, n))
                continue
            # Braces inside arguments and constructor member initialisers.
            if init or (
                ch == "{"
                and (
                    header.count("(") > header.count(")")
                    or re.search(r"\)\s*:(?!:)", header)
                    and re.search(r"[\w>]\s*$", header)
                )
            ):
                init += {"{": 1, "}": -1}.get(ch, 0)
                header += ch
                continue
            if ch == "{":
                pre = header.split("(")[0]
                if (
                    "(" not in header
                    and re.search(
                        r"\b(?:namespace|class|struct|union|extern)\b", header
                    )
                    and not re.search(r"\benum\b|=", header)
                ):
                    pass  # Namespaces, classes and linkage blocks are transparent.
                elif "(" not in header or re.search(
                    r"=|\b(?:class|struct|union|enum)\b",
                    re.sub(r"\boperator\b.*", "", pre, flags=re.S),
                ):
                    inner, kind = 1, ""
                else:
                    name = re.search(
                        r"((?:[\w~]+\s*::\s*)*(?:operator\b.*|~?\w+))\s*$", pre, re.S
                    )
                    kind = re.sub(r"\s+", "", name.group(1)) if name else "?"
                    inner, opened = 1, n
                header = ""
            elif ch in ";}":
                header = ""
            else:
                if not header.strip() and not ch.isspace():
                    start = n
                header += ch
        header += "\n"
    return found


def function_rows(
    names: Sequence[str], retired: dict[str, set[int]]
) -> list[FunctionRow]:
    """Attribute each area's remaining original code lines to top-level functions."""
    rows: list[FunctionRow] = []
    for path in git("ls-tree", "-r", "--name-only", BASELINE, "src/").splitlines():
        if not path.endswith(SOURCES) or area(path) not in names:
            continue
        text = show(BASELINE, path)
        lines = without_comments(text, path, strings=True).split("\n")
        code = code_lines(text, path)
        left = code - retired.get(path, set())
        found: list[tuple[str, int, set[int], bool]] = []
        for name, first, opened, last in spans(text, path):
            body = set(range(first, last + 1))
            signature = set(range(first, opened))
            header = "\n".join(lines[first - 1 : opened])
            initializer = re.search(r"\)\s*:(?!:)\s*", header)
            if initializer:
                signature = set(
                    range(first, first + header[: initializer.end()].count("\n"))
                )
            if re.fullmatch(r"[^{}]*\{", lines[opened - 1].strip()) and (
                not initializer or lines[opened - 1].strip() == "{"
            ):
                signature.add(opened)
            if re.fullmatch(r"};?", lines[last - 1].strip()):
                signature.add(last)
            facade = bool(body & code - left) and body & left <= signature
            found.append((name, first, body & left, facade))
            left -= body
        found.append(("(file scope)", min(left, default=0), left, False))
        rows += [
            FunctionRow(
                area=area(path),
                path=path,
                function=name,
                line=line,
                remaining=len(lines),
                facade=facade,
            )
            for name, line, lines, facade in found
            if lines
        ]
    return rows


def cache_directory() -> Path:
    """Shared by every worktree of the clone, as the code-line store is."""
    import migration

    return migration.COMMON_LOCAL / "growth-inputs"


def tool_sources() -> list[Path]:
    return sorted(Path(__file__).resolve().parent.rglob("*.py"))


def cache_key(base: str, head: str, whole_fork: bool, functions: object) -> str:
    """A result is a function of the pin, the two commits, the flags, the tools,
    Pygments, Git and the Git settings its diffs still read (#1213)."""
    key = hashlib.sha256()
    for part in (BASELINE, base, head, str(whole_fork), json.dumps(functions)):
        key.update(f"{part}\0".encode())
    key.update(code_lines_module.pygments.__version__.encode() + b"\0")
    for path in tool_sources():
        key.update(hashlib.sha256(path.read_bytes()).digest())
    for part in commit_cache.git_inputs(ROOT):
        key.update(hashlib.sha256(part).digest())
    return key.hexdigest()


def cached(
    key: str,
    compute: Callable[[], dict[str, Any]],
) -> dict[str, Any]:
    """The stored result for KEY, or one computed under the key's lock and stored."""
    path = cache_directory() / f"{key}.json"
    return commit_cache.stored(
        path,
        compute,
        lambda value: value if isinstance(value, dict) else None,
        "port-metrics",
    )


def compute(
    base: str, head: str, whole_fork: bool, functions: list[str] | None
) -> dict[str, Any]:
    keep_code_lines()
    retired: dict[str, set[int]] = {}
    result: dict[str, Any] = dict(
        metrics(base, head, whole_fork, retired_lines=retired)
    )
    if functions is not None:
        result["functions"] = function_rows(functions or AREAS, retired)
    result["all_lines"] = metrics(base, head, whole_fork, all_lines=True)
    return result


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--target",
        "--base",
        dest="target",
        default="origin/rust-migration",
        help="branch the PR targets; the before side is its merge base with --head, "
        "not the branch tip (default: origin/rust-migration)",
    )
    parser.add_argument(
        "--head", default="HEAD", help="revision to measure (default: HEAD)"
    )
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--whole-fork", action="store_true")
    parser.add_argument(
        "--functions",
        nargs="*",
        choices=AREAS,
        metavar="AREA",
        help="list remaining lines per function for these areas (default: all); "
        "implies --whole-fork",
    )
    args = parser.parse_args()
    args.whole_fork |= args.functions is not None
    base = (
        BASELINE
        if args.whole_fork
        else git("merge-base", args.target, args.head).strip()
    )
    head = git("rev-parse", f"{args.head}^{{commit}}").strip()
    result = cached(
        cache_key(base, head, args.whole_fork, args.functions),
        lambda: compute(base, head, args.whole_fork, args.functions),
    )
    if args.json:
        print(
            json.dumps(
                dict(
                    result,
                    base=base,
                    head=head,
                    metric_version=METRIC_VERSION,
                    metric_implementation=hashlib.sha256(
                        Path(__file__).read_bytes()
                        + Path(__file__).with_name("code_lines.py").read_bytes()
                    ).hexdigest(),
                    metric_scope=METRIC_SCOPE,
                    baseline=BASELINE,
                )
            )
        )
    else:
        print(
            f"Code lines (Pygments 2.19.2): Rust added: {result['rust']} "
            f"(.rs {result['rust_code']}, .txt {result['rust_text']}) | tooling added: {result['tooling']} | "
            f"C++ glue added: {result['glue']} | original C++ retired: {result['retired']} | "
            f"fork glue removed: {result['glue_removed']} | net glue: {result['net_glue']}"
        )
        legacy = result["all_lines"]
        print(
            "All lines: "
            + " | ".join(
                f"{key}: {legacy[key]}"
                for key in (
                    "rust",
                    "rust_code",
                    "rust_text",
                    "tooling",
                    "glue",
                    "retired",
                    "glue_removed",
                    "net_glue",
                )
            )
        )
        if args.whole_fork:
            for label, data in (("Code", result), ("All lines", legacy)):
                print(
                    f"{label}: whole-fork retired {data['whole_fork_retired']} / {data['original_total']} ({data['whole_fork_percent']:.2f}%); "
                    f"simulation retired {data['simulation_retired']} / {data['simulation_total']} ({data['simulation_percent']:.2f}%)"
                )
            print(
                "Area | original | retired | remaining | glue | compiled C++ (code lines)"
            )
            for name, row in (*result["areas"].items(), ("TOTAL", result["totals"])):
                print(
                    name
                    + " | "
                    + " | ".join(
                        str(row[k])
                        for k in (
                            "original",
                            "retired",
                            "remaining",
                            "glue",
                            "compiled",
                        )
                    )
                )
            print(
                f"Compiled C++: {result['compiled_cpp']} / {result['original_total']} ({result['compiled_percent']:.2f}%)"
            )
            evidence = result["evidence_cpp"]
            print(
                f"Evidence C++: tracked {evidence['tracked']} | generated non-record {evidence['generated']} | candidate/shared {evidence['candidate_shared']} | unresolved {evidence['unresolved']}"
            )
            embedded = result["embedded_cpp"]
            print(
                "Embedded C++ (outside the census, no retirement credit): "
                f"candidate-compiled Python strings {embedded['candidate_shared']} (in the upper bound) | "
                f"reference-only oracle recipes {embedded['reference_only']} | "
                f"original-body extraction sites {sum(embedded['extraction_sites'].values())}"
            )
            print(
                f"Fork C++ source census: {result['fork_cpp']} | candidate dependency upper bound (includes unresolved): {result['candidate_cpp_upper_bound']}"
            )
            print(
                f"Boundary: {result['boundary']['exports']} exports | {result['boundary']['callback_slots']} callback slots"
            )
        if args.functions is not None:
            rows = result["functions"]
            print("Area | file:line | function | remaining | facade (code lines)")
            for row in sorted(rows, key=lambda row: -row["remaining"]):
                print(
                    f"{row['area']} | {row['path']}:{row['line']} | {row['function']} | "
                    f"{row['remaining']} | {'facade' if row['facade'] else ''}"
                )
            for name in args.functions or AREAS:
                mine = [row for row in rows if row["area"] == name]
                facades = [row["remaining"] for row in mine if row["facade"]]
                print(
                    f"{name}: {len(mine)} rows sum {sum(row['remaining'] for row in mine)}"
                    f" (remaining {result['areas'][name]['remaining']}); "
                    f"{len(facades)} facades, {sum(facades)} lines"
                )


if __name__ == "__main__":
    main()
