#!/usr/bin/env python3
"""Verify Rust workspace hygiene, dependency inheritance, glob re-exports and feature powersets.

Implements the workspace checks from Microsoft's Pragmatic Rust Guidelines (docs/porting.md):
- M-CARGO-WORKSPACE & M-CRATES-IN-WORKSPACE: every crate under `rust/` is a workspace member
  with `publish = false`, `[lints] workspace = true`, workspace-inherited metadata, and
  dependencies declared in root `[workspace.dependencies]` (with `default-features = false` and
  exact `=` pins on external crates).
- M-STATIC-VERIFICATION (unused deps): every crate dependency is referenced by its sources.
- One import a line in the lists that every window port edits (`shared_lists.py`).
- M-NO-GLOB-REEXPORTS: no `pub use ...::*` glob re-exports in non-test Rust sources.
- M-FEATURES-ADDITIVE (`--feature-powerset`): each member crate's bounded additive feature set
  (`--no-default-features`, each single feature, the pairs of features that its sources gate
  together, and `--all-features`) compiles cleanly under `cargo check --locked`. Under local
  preflight (`OPENTTD_PREFLIGHT_BASE` / `--base-ref` outside CI), crates with no manifest,
  dependency, or feature-gated source changes skip the redundant local Cargo invocations while
  CI always runs the full additive matrix. Every run compares the number of these sets
  with the recorded one (`FEATURE_SETS`).
"""

import argparse
import os
import re
import subprocess
import tomllib
from collections.abc import Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from itertools import combinations
from pathlib import Path
from queue import SimpleQueue
from typing import Any

import shared_lists
from code_lines import persist_masks, without_comments

import migration

ROOT = Path(__file__).resolve().parents[1]
GLOB_REEXPORT = re.compile(r"(?m)^\s*pub(?:\s*\([^)]*\))?\s+use\s+[^;]*\*[^;]*;")
# Sound pre-filter: any file matching GLOB_REEXPORT after comments/strings are
# masked to spaces must contain `*` and `pub` followed by `use` or a comment/string.
GLOB_CANDIDATE = re.compile(
    r'\bpub\b(?:\s*\([^)]*\))?\s*(?:\buse\b|/\*|//|")|\bpub\s*\([^)]*(?:/\*|//|")'
)
FEATURE_GATE = re.compile(r'\bfeature\s*=\s*"')
FEATURE_GATED_MOD = re.compile(
    r'#\[\s*cfg\s*\([^]]*\bfeature\s*=\s*"[^"]*"[^]]*\)\s*\]'
    r"(?:\s*#\[[^]]*\])*"
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*;"
)
WORKSPACE_FEATURE_FILES = frozenset({"Cargo.toml", "Cargo.lock", "rust-toolchain.toml"})
# Features that open only helpers for tests, which no other feature changes: each is
# checked alone and with all, and not in pairs.
UNPAIRED = frozenset({"test-kit"})
# The feature sets that CI checks of each crate that has features. Each set is one
# `cargo check` in every PR's Quick and every merge group: #1669 took them from 32 to
# 75 unnoticed, by naming ten features in one file, and cost each merge 5 minutes (#1675).
FEATURE_SETS = {"openttd-gui": 4, "openttd-kernels": 41}
# A feature named in a gate, an expression or in code that a build script writes.
FEATURE_NAME = re.compile(r'\bfeature\s*=\s*\\?"([^"\\]+)\\?"')
# A `mod name;` item with the attributes before it.
MOD_DECLARATION = re.compile(
    r"((?:#\[[^]]*\]\s*)*)"
    r"(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*;"
)
PATH_ATTRIBUTE = re.compile(r'#\[\s*path\s*=\s*"([^"]+)"\s*\]')
# A gated `mod name;`, whose gate reaches the module's files as theirs (#1661).
GATED_MODULE = re.compile(
    r"#\[\s*cfg\s*\([^]]*\)\s*\](?:\s*#\[[^]]*\])*"
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+\w+\s*;"
)
# A build script's reads of features that only name libraries to link: `cargo
# check` links nothing, so they change no check (#1661).
LINK_LINE = re.compile(r'println!\(\s*"cargo:rustc-link-(?:lib|search)=[^"]*"\s*\)\s*;')
CFG_READ = re.compile(r'env::var(?:_os)?\(\s*"CARGO_CFG_\w+"\s*\)')
FEATURE_READ = re.compile(r'env::var_os\(\s*"(CARGO_FEATURE_\w+)"\s*\)\s*\.is_some\(\)')
CONDITION_GLUE = re.compile(
    r'\.is_some\(\)|\.is_none\(\)|\.as_deref\(\)|Ok\(\s*"[^"]*"\s*\)|[!=&|()\s]'
)
LINK_LOOP = re.compile(r"for\s*\(\s*(\w+)\s*,\s*\w+\s*\)\s*in\s*\[([^\]]*)\]\s*\{")
DYNAMIC_READ = re.compile(r"env::var(?:_os)?\(\s*&?([^\s\")]+)")
NAME_CONSTANT = re.compile(
    r'\bconst\s+(\w+)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"]*)"'
)
LOOP_ARRAY = re.compile(r"for\s*\(?\s*(\w+)[^\[{;]*\bin\s*\[([^\]]*)\]")
MACRO_DEFINITION = re.compile(r"macro_rules!\s*([a-zA-Z_][a-zA-Z0-9_]*)\s*([{(\[])")
CRATE_ROOT_DIRS = ("tests", "benches", "examples", "src/bin")
# Marks the files under a module that a cfg the build script sets gates.
BUILD_OUTPUT = "\0build-output"
PREFLIGHT_BASE_ENV = "OPENTTD_PREFLIGHT_BASE"
DEPENDENCY_SECTIONS = ("dependencies", "build-dependencies", "dev-dependencies")
INHERITED_PACKAGE_FIELDS = ("edition", "rust-version", "license")
GIT_REPO_ENV = frozenset(
    "GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY "
    "GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX".split()
)


@dataclass(frozen=True)
class CrateInfo:
    name: str
    rel_dir: str
    manifest: dict[str, Any]


@dataclass(frozen=True)
class ChangedFiles:
    resolved_base: str
    all_paths: frozenset[str]
    untracked: frozenset[str]


def load_toml(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def check_workspace_dependencies(ws_deps: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    for dep_name, spec in sorted(ws_deps.items()):
        if not isinstance(spec, dict):
            errors.append(
                f"Cargo.toml: [workspace.dependencies].{dep_name} must be a table"
            )
            continue
        if "path" in spec:
            continue
        version = spec.get("version")
        if not isinstance(version, str) or not version.startswith("="):
            errors.append(
                f"Cargo.toml: external workspace dependency {dep_name!r} must use an exact '=x.y.z' pin"
            )
        if spec.get("default-features") is not False:
            errors.append(
                f"Cargo.toml: external workspace dependency {dep_name!r} must set default-features = false"
            )
    return errors


def check_workspace_manifest(
    root: Path, workspace: dict[str, Any]
) -> tuple[list[str], list[CrateInfo]]:
    errors: list[str] = []
    members = workspace.get("members", [])
    member_set = set(members)
    discovered = sorted(
        str(p.parent.relative_to(root).as_posix())
        for p in (root / "rust").glob("*/Cargo.toml")
    )
    errors.extend(
        f"{rel}/Cargo.toml is not listed in [workspace.members]"
        for rel in discovered
        if rel not in member_set
    )
    errors.extend(
        f"workspace member {rel} has no Cargo.toml"
        for rel in members
        if not (root / rel / "Cargo.toml").is_file()
    )
    errors.extend(check_workspace_dependencies(workspace.get("dependencies", {})))

    crates: list[CrateInfo] = []
    for rel in members:
        manifest_path = root / rel / "Cargo.toml"
        if not manifest_path.is_file():
            continue
        manifest = load_toml(manifest_path)
        name = str(manifest.get("package", {}).get("name", rel))
        crates.append(CrateInfo(name=name, rel_dir=rel, manifest=manifest))
    return errors, crates


def check_member_manifest(crate: CrateInfo, ws_deps: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    manifest_rel = f"{crate.rel_dir}/Cargo.toml"
    pkg = crate.manifest.get("package", {})
    if pkg.get("publish") is not False:
        errors.append(f"{manifest_rel}: package.publish must be false")
    for field in INHERITED_PACKAGE_FIELDS:
        val = pkg.get(field)
        if not isinstance(val, dict) or val.get("workspace") is not True:
            errors.append(
                f"{manifest_rel}: package.{field} must inherit workspace = true"
            )
    lints = crate.manifest.get("lints")
    if not isinstance(lints, dict) or lints.get("workspace") is not True:
        errors.append(f"{manifest_rel}: [lints] must set workspace = true")

    for section in DEPENDENCY_SECTIONS:
        deps = crate.manifest.get(section, {})
        if not isinstance(deps, dict):
            continue
        for dep_name, spec in sorted(deps.items()):
            if not isinstance(spec, dict) or spec.get("workspace") is not True:
                errors.append(
                    f"{manifest_rel}: [{section}].{dep_name} must inherit workspace = true"
                )
            elif dep_name not in ws_deps:
                errors.append(
                    f"{manifest_rel}: [{section}].{dep_name} missing from root [workspace.dependencies]"
                )
    return errors


def crate_source_files(crate_dir: Path) -> list[Path]:
    paths: list[Path] = []
    for subdir in ("src", "tests"):
        directory = crate_dir / subdir
        if directory.is_dir():
            paths.extend(sorted(directory.rglob("*.rs")))
    return paths


def section_dep_names(manifest: Mapping[str, Any], section: str) -> list[str]:
    deps = manifest.get(section, {})
    return sorted(deps) if isinstance(deps, dict) else []


def find_unused_in_files(
    crate_rel: str,
    paths: Sequence[Path],
    section_deps: Sequence[tuple[str, str]],
) -> list[str]:
    remaining: dict[tuple[str, str], re.Pattern[str]] = {
        (section, dep): re.compile(rf"\b{re.escape(dep.replace('-', '_'))}\b")
        for section, dep in section_deps
    }
    if not remaining:
        return []
    for path in paths:
        text = path.read_text(encoding="utf-8")
        candidates = [key for key, pattern in remaining.items() if pattern.search(text)]
        if not candidates:
            continue
        clean = without_comments(text, str(path))
        for key in candidates:
            if remaining[key].search(clean):
                del remaining[key]
        if not remaining:
            break
    return [
        f"{crate_rel}/Cargo.toml: unused dependency {dep!r} in [{section}]"
        for section, dep in section_deps
        if (section, dep) in remaining
    ]


def check_unused_dependencies(root: Path, crate: CrateInfo) -> list[str]:
    crate_dir = root / crate.rel_dir
    src_deps = [
        (section, dep)
        for section in ("dependencies", "dev-dependencies")
        for dep in section_dep_names(crate.manifest, section)
    ]
    build_deps = [
        ("build-dependencies", dep)
        for dep in section_dep_names(crate.manifest, "build-dependencies")
    ]
    errors = find_unused_in_files(
        crate.rel_dir, crate_source_files(crate_dir), src_deps
    )
    build_rs = crate_dir / "build.rs"
    build_files = [build_rs] if build_rs.is_file() else []
    # The modules of the build script.
    build_files += sorted((crate_dir / "build").rglob("*.rs"))
    errors.extend(find_unused_in_files(crate.rel_dir, build_files, build_deps))
    return errors


def check_glob_reexports(root: Path, crate: CrateInfo) -> list[str]:
    errors: list[str] = []
    src_dir = root / crate.rel_dir / "src"
    if not src_dir.is_dir():
        return errors
    for path in sorted(src_dir.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        if "*" not in text or not GLOB_CANDIDATE.search(text):
            continue
        rel = path.relative_to(root).as_posix()
        clean = without_comments(text, rel, strings=True)
        for match in GLOB_REEXPORT.finditer(clean):
            line = clean[: match.start()].count("\n") + 1
            errors.append(
                f"{rel}:{line}: glob re-export is forbidden (M-NO-GLOB-REEXPORTS); list exported items explicitly"
            )
    return errors


def additive_feature_sets(
    features: Sequence[str], pairs: set[tuple[str, str]] | None = None
) -> list[tuple[str, ...]]:
    """Additive feature checks: none, each single feature, the given pairs, and all.

    With none, each one alone and all, each two features already meet in all four
    ways, on and off. A pair alone adds only items that need both, so `pairs` (all
    by default) names the pairs whose gates meet (`gated_feature_pairs`, #1661)."""
    ordered = sorted(features)
    if not ordered:
        return []
    combos: list[tuple[str, ...]] = [(), *((name,) for name in ordered)]
    if len(ordered) > 2:
        combos.extend(
            pair
            for pair in combinations((n for n in ordered if n not in UNPAIRED), 2)
            if pairs is None or pair in pairs
        )
    if len(ordered) >= 2:
        combos.append(tuple(ordered))
    return combos


def enabled_features(combo: Sequence[str], table: Mapping[str, Any]) -> frozenset[str]:
    """The features that Cargo turns on for `combo`, with those they enable."""
    enabled: set[str] = set()
    pending = list(combo)
    while pending:
        name = pending.pop()
        if name in enabled:
            continue
        enabled.add(name)
        implied = table.get(name, [])
        if isinstance(implied, list):
            pending.extend(n for n in implied if isinstance(n, str) and n in table)
    return frozenset(enabled)


def distinct_feature_sets(
    combos: Sequence[tuple[str, ...]], table: Mapping[str, Any]
) -> list[tuple[str, ...]]:
    """Drop each combination that turns on the same features as one before it."""
    seen: set[frozenset[str]] = set()
    kept: list[tuple[str, ...]] = []
    for combo in combos:
        enabled = enabled_features(combo, table)
        if enabled not in seen:
            seen.add(enabled)
            kept.append(combo)
    return kept


def macro_bodies(text: str) -> dict[str, str]:
    """The body of each `macro_rules!` in `text`, by name."""
    bodies: dict[str, str] = {}
    for match in MACRO_DEFINITION.finditer(text):
        opening = match.group(2)
        closing = {"{": "}", "(": ")", "[": "]"}[opening]
        depth, end = 1, match.end()
        while depth and end < len(text):
            depth += {opening: 1, closing: -1}.get(text[end], 0)
            end += 1
        bodies[match.group(1)] = (
            bodies.get(match.group(1), "") + text[match.end() : end]
        )
    return bodies


def crate_roots(crate_dir: Path) -> list[Path]:
    roots = [
        crate_dir / "src/lib.rs",
        crate_dir / "src/main.rs",
        crate_dir / "build.rs",
    ]
    for name in CRATE_ROOT_DIRS:
        roots.extend(sorted((crate_dir / name).glob("*.rs")))
        roots.extend(sorted((crate_dir / name).glob("*/main.rs")))
    return [path for path in roots if path.is_file()]


def crate_texts(crate_dir: Path) -> dict[Path, str]:
    """Each Rust file of the crate outside build output. The comments of those that
    name a feature are masked; elsewhere a comment can only add pairs."""
    texts: dict[Path, str] = {}
    for path in sorted(crate_dir.rglob("*.rs")):
        if "target" in path.relative_to(crate_dir).parts:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        texts[path] = (
            without_comments(text, str(path)) if "feature" in text.lower() else text
        )
    return texts


def macro_features(texts: Mapping[Path, str], known: set[str]) -> dict[str, set[str]]:
    """The features that each of the crate's `macro_rules!` names, by macro."""
    macros: dict[str, set[str]] = {}
    for text in texts.values():
        for name, body in macro_bodies(text).items():
            gates = set(FEATURE_NAME.findall(body)) & known
            if gates:
                macros.setdefault(name, set()).update(gates)
    return macros


def module_files(path: Path, text: str, is_root: bool) -> list[tuple[str, list[Path]]]:
    """Each `mod name;` in a file: its attributes and the files it may load."""
    folder = path.parent if is_root or path.name == "mod.rs" else path.with_suffix("")
    # `text` has its comments masked already: mask strings and braces in chars.
    structure = re.sub(
        r'"(?:\\.|[^"\\])*"|\'[{}]\'', lambda m: " " * len(m.group(0)), text
    )
    found: list[tuple[str, list[Path]]] = []
    depth, scanned = 0, 0
    for match in MOD_DECLARATION.finditer(structure):
        part = structure[scanned : match.start()]
        depth, scanned = depth + part.count("{") - part.count("}"), match.start()
        match = MOD_DECLARATION.match(text, match.start()) or match
        if depth:
            # Inside an inline module: its file is left to the unreached files.
            continue
        attributes, name = match.groups()
        own_path = PATH_ATTRIBUTE.search(attributes)
        if own_path:
            found.append((attributes, [path.parent / own_path.group(1)]))
        else:
            found.append(
                (attributes, [folder / f"{name}.rs", folder / name / "mod.rs"])
            )
    return found


def module_gates(
    crate_dir: Path,
    texts: Mapping[Path, str],
    known: set[str],
    set_names: frozenset[str] = frozenset(),
) -> tuple[dict[Path, set[str]], set[Path]]:
    """Each reached file's module gates, gathered down every module path to it, and
    the files of the build script. A gate that names a cfg the build script sets
    (`set_names`) adds `BUILD_OUTPUT`."""
    by_real = {path.resolve(): path for path in texts}
    roots = crate_roots(crate_dir)
    build_files = {crate_dir / "build.rs"}
    outer: dict[Path, set[str]] = {root: set() for root in roots}
    pending = list(roots)
    while pending:
        path = pending.pop()
        if path not in texts:
            continue
        for attributes, candidates in module_files(path, texts[path], path in roots):
            real = next((c.resolve() for c in candidates if c.is_file()), None)
            child = by_real.get(real) if real else None
            if child is None:
                continue
            gates = outer[path] | (set(FEATURE_NAME.findall(attributes)) & known)
            if any(re.search(rf"\b{name}\b", attributes) for name in set_names):
                gates.add(BUILD_OUTPUT)
            if path in build_files:
                build_files.add(child)
            if child not in outer or not gates <= outer[child]:
                outer[child] = outer.get(child, set()) | gates
                pending.append(child)
    return outer, build_files


def block_end(text: str, opening: int) -> int:
    """The index after the brace that closes the one at `opening`."""
    depth, end = 1, opening + 1
    while depth and end < len(text):
        depth += {"{": 1, "}": -1}.get(text[end], 0)
        end += 1
    return end


def only_links(body: str) -> bool:
    """Whether a block does nothing but name libraries to link, maybe per target."""
    rest = LINK_LINE.sub(" ", body)
    while True:
        inner = re.search(
            r"\bif\s([^{};]*)\{([^{}]*)\}(?:\s*else\s*\{([^{}]*)\})?", rest
        )
        if inner is None:
            return not rest.strip()
        condition, *bodies = inner.groups()
        if CONDITION_GLUE.sub("", CFG_READ.sub("", condition)) or any(
            (part or "").strip() for part in bodies
        ):
            return False
        rest = rest[: inner.start()] + rest[inner.end() :]


def link_only_reads(text: str) -> str:
    """`text` without the feature reads that only name libraries to link."""
    for match in reversed(list(LINK_LOOP.finditer(text))):
        end = block_end(text, match.end() - 1)
        body = re.sub(
            rf"env::var_os\(\s*{match.group(1)}\s*\)",
            'env::var_os("CARGO_FEATURE_LOOP")',
            text[match.end() : end - 1],
        )
        if (
            re.fullmatch(r"[^\[\]]*", match.group(2))
            and link_only_reads(body).strip() == ""
        ):
            text = text[: match.start()] + " " + text[end:]
    for match in reversed(list(re.finditer(r"\bif\s([^{};]*)\{", text))):
        condition = match.group(1)
        reads = FEATURE_READ.findall(condition)
        rest = CONDITION_GLUE.sub("", CFG_READ.sub("", FEATURE_READ.sub("", condition)))
        end = block_end(text, match.end() - 1)
        # An `else` acts when the feature is off, so the read stays.
        has_else = re.match(r"\s*else\b", text[end:]) is not None
        if (
            len(reads) == 1
            and not rest
            and not has_else
            and only_links(text[match.end() : end - 1])
        ):
            text = text[: match.start()] + " " + text[end:]
    return text


def build_script_reads(text: str, known: set[str]) -> set[str]:
    """The features that a build script may read for a check: all it reads but
    those that only name libraries to link, or all if it computes a name."""
    rest = link_only_reads(text)
    env_names = {
        "CARGO_FEATURE_" + name.upper().replace("-", "_"): name for name in known
    }
    named = re.findall(r"CARGO_FEATURE_\w*", rest)
    if (
        "CARGO_CFG_FEATURE" in rest
        or "env::vars" in rest
        or any(name not in env_names for name in named)
        or any(not plain_read(key, rest) for key in DYNAMIC_READ.findall(rest))
    ):
        return set(known)
    return {env_names[name] for name in named}


def build_script_outputs(text: str) -> set[str] | None:
    """The cfg and environment names that a build script sets for the compiler,
    or None if it computes one."""
    constants = dict(NAME_CONSTANT.findall(text))
    loops = dict(LOOP_ARRAY.findall(text))
    names: set[str] = set()
    for name in re.findall(r"cargo::?rustc-(?:cfg|env)=([^\s=\"]*)", text):
        braced = re.fullmatch(r"\{(\w+)\}", name)
        if braced is None:
            if not re.fullmatch(r"\w+", name):
                return None
            names.add(name)
        elif braced.group(1) in constants:
            names.add(constants[braced.group(1)])
        elif braced.group(1) in loops:
            # The loop binds the first of each tuple, or each item.
            array = loops[braced.group(1)]
            firsts = re.findall(r'\(\s*"(\w+)"', array)
            names.update(firsts or re.findall(r'"(\w+)"', array))
        else:
            return None
    return names


def plain_read(key: str, text: str) -> bool:
    """Whether an `env::var` of `key`, a name the script computes, reads no feature:
    a constant, or a loop's name over an array, that names no feature."""
    constants = dict(NAME_CONSTANT.findall(text))
    if key in constants:
        return not constants[key].startswith("CARGO_FEATURE")
    arrays = [array for name, array in LOOP_ARRAY.findall(text) if name == key]
    return bool(arrays) and not any("CARGO_FEATURE" in array for array in arrays)


def same_module_pairs(text: str, known: set[str]) -> set[tuple[str, str]]:
    """The gates of the `mod name;` items of one file that declare the same name."""
    gates: dict[str, set[str]] = {}
    count: dict[str, int] = {}
    for match in MOD_DECLARATION.finditer(text):
        attributes, name = match.groups()
        gates.setdefault(name, set()).update(
            set(FEATURE_NAME.findall(attributes)) & known
        )
        count[name] = count.get(name, 0) + 1
    pairs: set[tuple[str, str]] = set()
    for name, names in gates.items():
        if count[name] > 1:
            pairs.update(combinations(sorted(names), 2))
    return pairs


def gated_feature_pairs(
    crate_dir: Path, features: Sequence[str]
) -> set[tuple[str, str]]:
    """Pairs of features that the crate's sources gate together, in sorted order.

    Two features meet in a file that names both outside gated `mod name;` items,
    whether in one gate, nested ones or gated `use`s, in two gated `mod` items of
    one name, in a file under a module gated on one that names the other, or in a
    macro that such a file calls. The features a build script reads
    (`build_script_reads`) meet each other and those of each file that includes
    code it writes or names a cfg or variable it sets, and the features in code it
    writes meet those of each file that includes it. A Rust file that no module path reaches, as under
    an inline module, meets every feature if it names or expands any."""
    known = {name for name in features if name not in UNPAIRED}
    texts = crate_texts(crate_dir)
    named = {
        path: set(FEATURE_NAME.findall(GATED_MODULE.sub(" ", text))) & known
        for path, text in texts.items()
    }
    macros = macro_features(texts, known)
    outer, build_files = module_gates(crate_dir, texts, known)
    generated = set().union(*(named[path] for path in build_files if path in named))
    builds = [texts[path] for path in sorted(build_files) if path in texts]
    reads = set().union(*(build_script_reads(text, known) for text in builds))
    outputs = [build_script_outputs(text) for text in builds]
    set_names = frozenset().union(*(names for names in outputs if names is not None))
    # Again, now following the cfgs that the build script sets into modules.
    outer, _ = module_gates(crate_dir, texts, known, set_names)
    consumed: set[str] = set()
    pairs: set[tuple[str, str]] = set()
    for path, text in texts.items():
        if path in build_files:
            continue
        meeting = named[path] | (outer.get(path, set()) - {BUILD_OUTPUT})
        for name, gates in macros.items():
            if re.search(rf"\b{name}\s*!", text):
                meeting |= gates
        if "OUT_DIR" in text and "include!" in text:
            meeting |= generated
        if path not in outer and meeting:
            meeting = known
        pairs.update(combinations(sorted(meeting), 2))
        pairs |= same_module_pairs(texts[path], known)
        if (
            None in outputs
            or "OUT_DIR" in text
            or BUILD_OUTPUT in outer.get(path, set())
            or any(re.search(rf"\b{name}\b", text) for name in set_names)
        ):
            consumed |= meeting
    # What a build script reads can reach any file that reads what it sets.
    pairs.update(
        (min(read, other), max(read, other))
        for read in reads
        for other in consumed | reads
        if read != other
    )
    return pairs


def running_in_ci(environ: Mapping[str, str] | None = None) -> bool:
    env = os.environ if environ is None else environ
    return (
        env.get("CI", "").lower() == "true"
        or env.get("GITHUB_ACTIONS", "").lower() == "true"
    )


def effective_base_ref(
    cli_base_ref: str | None, environ: Mapping[str, str] | None = None
) -> str | None:
    if cli_base_ref:
        return cli_base_ref
    if running_in_ci(environ):
        return None
    env = os.environ if environ is None else environ
    value = env.get(PREFLIGHT_BASE_ENV, "").strip()
    return value or None


def clean_git_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if k not in GIT_REPO_ENV}


def git_run(root: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *args],
        cwd=root,
        env=clean_git_env(),
        capture_output=True,
        text=True,
        check=False,
    )


def git_changed_files(root: Path, base_ref: str) -> ChangedFiles | None:
    """Changed paths since `base_ref` (committed, staged, unstaged, and untracked).

    Returns None if Git cannot resolve `base_ref` so callers fail closed.
    """
    merge_base = git_run(root, "merge-base", base_ref, "HEAD")
    resolved = (
        merge_base.stdout.strip()
        if merge_base.returncode == 0 and merge_base.stdout.strip()
        else base_ref
    )
    diff = git_run(root, "diff", "--name-only", resolved)
    if diff.returncode != 0:
        return None
    untracked = git_run(root, "ls-files", "--others", "--exclude-standard")
    if untracked.returncode != 0:
        return None
    untracked_set = frozenset(
        line.strip() for line in untracked.stdout.splitlines() if line.strip()
    )
    tracked_set = frozenset(
        line.strip() for line in diff.stdout.splitlines() if line.strip()
    )
    return ChangedFiles(
        resolved_base=resolved,
        all_paths=tracked_set | untracked_set,
        untracked=untracked_set,
    )


def has_feature_gate_file(root: Path, crate_paths: Sequence[str]) -> bool:
    """Whether any changed Rust file in the crate currently contains a feature gate."""
    for rel in crate_paths:
        if not rel.endswith(".rs"):
            continue
        path = root / rel
        if path.is_file() and FEATURE_GATE.search(
            path.read_text(encoding="utf-8", errors="replace")
        ):
            return True
    return False


def feature_gated_mod_names(path: Path) -> set[str]:
    if not path.is_file():
        return set()
    text = path.read_text(encoding="utf-8", errors="replace")
    if not FEATURE_GATE.search(text):
        return set()
    return set(FEATURE_GATED_MOD.findall(without_comments(text, str(path))))


def is_path_under_gated_mod(
    src_dir: Path,
    parts: tuple[str, ...],
    checked: dict[Path, set[str]],
) -> bool:
    for depth, segment in enumerate(parts):
        mod_name = segment.removesuffix(".rs")
        if depth == 0:
            parents = (src_dir / "lib.rs", src_dir / "main.rs")
        else:
            parent_dir = src_dir.joinpath(*parts[:depth])
            parents = (parent_dir / "mod.rs", parent_dir.with_suffix(".rs"))
        for parent in parents:
            if parent not in checked:
                checked[parent] = feature_gated_mod_names(parent)
            if mod_name in checked[parent]:
                return True
    return False


def has_feature_gated_ancestor(
    root: Path, crate: CrateInfo, crate_paths: Sequence[str]
) -> bool:
    """Whether any changed source file sits under a `cfg(feature = ...)` `mod` item."""
    src_prefix = f"{crate.rel_dir}/src/"
    src_dir = root / src_prefix
    checked: dict[Path, set[str]] = {}
    return any(
        rel.endswith(".rs")
        and rel.startswith(src_prefix)
        and is_path_under_gated_mod(
            src_dir, Path(rel[len(src_prefix) :]).parts, checked
        )
        for rel in crate_paths
    )


def reverse_workspace_deps(crates: Sequence[CrateInfo]) -> dict[str, set[str]]:
    """Map each workspace crate name to workspace crates that depend on it."""
    crate_names = {crate.name for crate in crates}
    reverse: dict[str, set[str]] = {crate.name: set() for crate in crates}
    for crate in crates:
        for section in DEPENDENCY_SECTIONS:
            deps = crate.manifest.get(section, {})
            if not isinstance(deps, dict):
                continue
            for dep_name, spec in deps.items():
                target = (
                    spec.get("package", dep_name)
                    if isinstance(spec, dict)
                    else dep_name
                )
                if target in crate_names and target != crate.name:
                    reverse[target].add(crate.name)
    return reverse


def affected_by_dep_changes(
    crates: Sequence[CrateInfo], changes: ChangedFiles
) -> set[str]:
    """Workspace crates that transitively depend on a crate with changed files."""
    reverse = reverse_workspace_deps(crates)
    pending = [
        crate.name
        for crate in crates
        if any(p.startswith(f"{crate.rel_dir}/") for p in changes.all_paths)
    ]
    affected: set[str] = set()
    while pending:
        dep_name = pending.pop()
        for dependent in reverse.get(dep_name, ()):
            if dependent not in affected:
                affected.add(dependent)
                pending.append(dependent)
    return affected


def crate_feature_surface_changed(
    root: Path, crate: CrateInfo, changes: ChangedFiles
) -> bool:
    """Whether manifest or feature-gated source edits require checking `crate`."""
    if changes.all_paths & WORKSPACE_FEATURE_FILES:
        return True
    prefix = f"{crate.rel_dir}/"
    if (
        f"{prefix}Cargo.toml" in changes.all_paths
        or f"{prefix}build.rs" in changes.all_paths
    ):
        return True
    crate_paths = [p for p in changes.all_paths if p.startswith(prefix)]
    if not crate_paths:
        return False
    if has_feature_gate_file(root, crate_paths) or has_feature_gated_ancestor(
        root, crate, crate_paths
    ):
        return True
    diff = git_run(root, "diff", "-U0", changes.resolved_base, "--", crate.rel_dir)
    if diff.returncode != 0:
        return True
    return any(
        not line.startswith(("+++", "---"))
        and line.startswith(("+", "-"))
        and FEATURE_GATE.search(line[1:])
        for line in diff.stdout.splitlines()
    )


def cargo_check_features(
    root: Path, crate: CrateInfo, combos: Sequence[tuple[str, ...]], env: dict[str, str]
) -> list[str]:
    """Check each combination, on CI as many side by side as the runner has cores.

    One check keeps about one core busy, and the pairs grow with the square of the
    features (#1594). Cargo locks a target folder for a whole command, so each check
    that runs beside another has a sibling target folder of its own: nesting one
    inside another races with Cargo's atomic target-folder creation (#1742). The
    first is the usual one."""
    workers = min(os.cpu_count() or 1, len(combos)) if running_in_ci() else 1
    target = Path(env.get("CARGO_TARGET_DIR") or root / "target")
    if target.name in ("", ".."):
        target = (root / target).resolve()
    folders: SimpleQueue[Path] = SimpleQueue()
    for number in range(workers):
        folders.put(
            target.with_name(f"{target.name}-features-{number}") if number else target
        )

    def check(combo: tuple[str, ...]) -> str | None:
        cmd = [
            "cargo",
            "check",
            "--package",
            crate.name,
            "--locked",
            "--no-default-features",
        ]
        if combo:
            cmd.extend(["--features", ",".join(combo)])
        folder = folders.get()
        try:
            result = subprocess.run(
                cmd,
                cwd=root,
                env=env | {"CARGO_TARGET_DIR": str(folder)},
                capture_output=True,
                text=True,
            )
        finally:
            folders.put(folder)
        if result.returncode == 0:
            return None
        label = ",".join(combo) or "<none>"
        return (
            f"{crate.name} failed feature combination [{label}]:\n"
            + result.stderr[-2000:]
        )

    with ThreadPoolExecutor(max_workers=workers) as pool:
        return [error for error in pool.map(check, combos) if error is not None]


def crate_feature_sets(root: Path, crate: CrateInfo) -> list[tuple[str, ...]]:
    """The feature sets of the crate that CI checks."""
    table = crate.manifest.get("features", {})
    pairs = gated_feature_pairs(root / crate.rel_dir, list(table))
    return distinct_feature_sets(additive_feature_sets(list(table), pairs), table)


def check_feature_set_count(
    root: Path, crate: CrateInfo, recorded: Mapping[str, int]
) -> list[str]:
    """Refuse a number of feature sets that is not the recorded one. A lower one is
    refused too, or the next growth up to the old record would pass unseen."""
    count = len(crate_feature_sets(root, crate))
    if count == recorded.get(crate.name, 0):
        return []
    return [
        f"{crate.name} has {count} feature sets to check and FEATURE_SETS "
        f"(tools/check-rust-workspace.py) records {recorded.get(crate.name, 0)}. Each "
        "is a cargo check in every Quick and merge group, and a file that names "
        "several features pairs them all: give each independent gate a file of its "
        "own (as rust/openttd-kernels/src/survey/libraries/), or record the new "
        "number and say in the PR body why it changed"
    ]


def check_feature_powerset(
    root: Path, crates: list[CrateInfo], *, base_ref: str | None = None
) -> list[str]:
    errors: list[str] = []
    changes = git_changed_files(root, base_ref) if base_ref else None
    dep_affected = affected_by_dep_changes(crates, changes) if changes else set()
    env = (
        migration.driver_environment()
        if root.resolve() == ROOT
        else migration.environment()
    )
    for crate in crates:
        combos = crate_feature_sets(root, crate)
        if not combos:
            continue
        if (
            changes is not None
            and crate.name not in dep_affected
            and not crate_feature_surface_changed(root, crate, changes)
        ):
            print(
                f"Skipping local feature checks for {crate.name} "
                f"(no manifest, dependency, or feature-gate changes since {changes.resolved_base[:10]}; "
                "CI checks all additive combinations)"
            )
            continue
        if changes is not None:
            # With none and with all, each gated item is compiled and left out
            # once. CI's Quick checks the combinations between (#1452).
            combos = list(dict.fromkeys((combos[0], combos[-1])))
        errors.extend(cargo_check_features(root, crate, combos, env))
    return errors


def check_all(
    root: Path, *, feature_powerset: bool = False, base_ref: str | None = None
) -> list[str]:
    cargo_toml = root / "Cargo.toml"
    workspace = load_toml(cargo_toml).get("workspace", {})
    ws_deps = workspace.get("dependencies", {})
    errors, crates = check_workspace_manifest(root, workspace)
    errors.extend(shared_lists.shape_errors(root))
    for crate in crates:
        errors.extend(check_member_manifest(crate, ws_deps))
        errors.extend(check_unused_dependencies(root, crate))
        errors.extend(check_glob_reexports(root, crate))
        if root == ROOT:
            errors.extend(check_feature_set_count(root, crate, FEATURE_SETS))
    if feature_powerset and not errors:
        errors.extend(check_feature_powerset(root, crates, base_ref=base_ref))
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--feature-powerset",
        action="store_true",
        help="run cargo check over each workspace crate's bounded additive feature set",
    )
    parser.add_argument(
        "--base-ref",
        default=None,
        help="skip local feature-matrix cargo checks for crates without manifest or feature-gate changes since this ref, and check the others with no feature and with all",
    )
    args = parser.parse_args()
    base_ref = effective_base_ref(args.base_ref)
    if ROOT == migration.ROOT:
        persist_masks(migration.COMMON_LOCAL / "growth-inputs")
    errors = check_all(ROOT, feature_powerset=args.feature_powerset, base_ref=base_ref)
    for error in errors:
        print(error)
    print(f"Rust workspace checks: {len(errors)} errors")
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())
