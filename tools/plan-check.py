#!/usr/bin/env python3
"""Read-only planner and plan-review pre-check (#1799).

Simulates deleting files, symbols, exports, and scenarios in memory without
modifying the working tree, and inspects `.sav` files for planning premises.

Subcommands:
  delete  Simulate deletions/retirements: broken #includes, surviving refs,
          simulated orphan-exports delta (free fns, member wrappers, C++ alias
          globals, Rust export_name statics, fixture helpers, stale kept rows,
          unincluded headers), scenario lists/floors, and Rust pub/cfg lookup.
  save    Summarize `.sav` files for scenario planning (MAPS, MAPH, DATE,
          PATS, NGRF, PLYR, VEHS, STNN loading_vehicles, LGRP).
"""

from __future__ import annotations

import argparse
import ast
import importlib.util
import re
import subprocess
import sys
from collections import defaultdict
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from types import ModuleType

from code_lines import persist_repo_masks, without_comments

TOOLS_DIR = Path(__file__).resolve().parent
ROOT = TOOLS_DIR.parent

TRACKED_ROOTS = (
    "src",
    "rust",
    "tools",
    "migration",
    "cmake",
    ".github",
    "CMakeLists.txt",
    "Cargo.toml",
)
TEXT_SUFFIXES = {
    ".cpp",
    ".c",
    ".cc",
    ".h",
    ".hpp",
    ".inc",
    ".mm",
    ".m",
    ".in",
    ".rc",
    ".rs",
    ".py",
    ".txt",
    ".json",
    ".yml",
    ".yaml",
    ".cmake",
    ".toml",
    ".nut",
    ".scr",
}
SCAN_EXCLUDE = ("tools/plan-check.py", "tools/test-plan-check.py")
MEMCHECK_FLOOR = 10
MEMORY_CHECK_FLOOR = 100

CPP_ALIAS_GLOBAL = re.compile(
    r"^[ \t]*(?!return\b|using\b|typedef\b)"
    r"[\w:<>, \t*&()]+?(?:(?:\w+::)|[*& \t])([A-Za-z_]\w*)[ \t]*(?:\[[^\]]*\])?[ \t]*="
    r"[^;{}]*\b(openttd_rust_\w+)\b[^;{}]*;"
)
RUST_EXPORT_STATIC = re.compile(r'#\[(?:unsafe\()?export_name\s*=\s*"([^"]+)"\)?\]')
RUST_NO_MANGLE_STATIC = re.compile(
    r"#\[(?:unsafe\()?no_mangle\)?\]\s*(?:#\[(?:[^\[\]]|\[[^\[\]]*\])*\]\s*)*"
    r"(?:pub(?:\([^)]*\))?\s+)?static\s+(?:mut\s+)?([A-Za-z_]\w*)\b"
)
IN_CLASS_METHOD = re.compile(
    r"(?m)^[ \t]+(?:(?:inline|static|virtual|constexpr|explicit)[ \t]+)*"
    r"[^;{}\n]*?[*& \t]([A-Za-z_]\w*)[ \t]*\([^;{}()\n]*\)"
    r"[ \t]*(?:(?:const|noexcept|override|final)\b[ \t]*)*\r?\n?[ \t]*\{"
)
RUST_ITEM_DEF = re.compile(
    r"^[ \t]*(pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(?:const\s+)?(?:async\s+)?"
    r'(?:extern\s+(?:"[^"]*"\s+)?)?'
    r"(fn|struct|enum|trait|type|static|const|mod)\s+(?:mut\s+)?([A-Za-z_]\w*)\b"
)
RUST_CFG_ATTR = re.compile(r"^[ \t]*#\[cfg\((.*)\)\]\s*$")
EXTERN_DECL_LINE = re.compile(r"^[ \t]*extern\b[^={]*;(?:[ \t]*(?://.*|/\*.*\*/))?\s*$")
PATS_KEYS = (
    "construction.command_pause_level",
    "construction.freeform_edges",
    "difficulty.economy",
    "economy.type",
    "economy.larger_towns",
    "economy.timekeeping_units",
    "game_creation.landscape",
    "game_creation.starting_year",
    "vehicle.dynamic_engines",
    "vehicle.never_expire_vehicles",
    "station.never_expire_airports",
)

_ORPHANS: ModuleType | None = None


def _orphans() -> ModuleType:
    """Load tools/orphan-exports.py once so we reuse its exact scanners."""
    global _ORPHANS
    if _ORPHANS is None:
        spec = importlib.util.spec_from_file_location(
            "orphan_exports_mod", TOOLS_DIR / "orphan-exports.py"
        )
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        spec.loader.exec_module(module)
        _ORPHANS = module
    return _ORPHANS


def _is_text_path(path: str) -> bool:
    name = PurePosixPath(path).name
    return PurePosixPath(path).suffix in TEXT_SUFFIXES or name in {
        "CMakeLists.txt",
        "Cargo.toml",
    }


def load_files(root: Path, ref: str | None = None) -> dict[str, str]:
    """Load tracked text sources from the working tree or a git revision."""
    if ref is None:
        paths = subprocess.run(
            ["git", "ls-files", "--", *TRACKED_ROOTS],
            cwd=root,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.splitlines()
        out: dict[str, str] = {}
        for rel in paths:
            if not _is_text_path(rel):
                continue
            full = root / rel
            if full.is_file():
                out[rel] = full.read_text(errors="replace")
        return out
    return _load_files_at_ref(root, ref)


def _load_files_at_ref(root: Path, ref: str) -> dict[str, str]:
    """Read tracked text blobs at `ref` using one batched `git cat-file` call."""
    listed = subprocess.run(
        ["git", "ls-tree", "-r", "--name-only", ref, "--", *TRACKED_ROOTS],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.splitlines()
    wanted = [p for p in listed if _is_text_path(p)]
    if not wanted:
        return {}
    query = "".join(f"{ref}:{p}\n" for p in wanted).encode()
    raw = subprocess.run(
        ["git", "cat-file", "--batch"],
        cwd=root,
        input=query,
        check=True,
        capture_output=True,
    ).stdout
    files: dict[str, str] = {}
    pos = 0
    for rel in wanted:
        nl = raw.find(b"\n", pos)
        if nl < 0:
            break
        header = raw[pos:nl].decode("utf-8", errors="replace").strip()
        pos = nl + 1
        if not header or header.endswith(" missing"):
            continue
        size = int(header.split()[2])
        blob = raw[pos : pos + size]
        pos += size + 1  # trailing LF
        files[rel] = blob.decode("utf-8", errors="replace")
    return files


def expand_deletions(files: dict[str, str], requested: list[str]) -> set[str]:
    """Resolve file and directory-prefix deletion arguments against tracked files."""
    deleted: set[str] = set()
    for raw in requested:
        norm = raw.strip()
        while norm.startswith("./"):
            norm = norm[2:]
        norm = norm.lstrip("/")
        if not norm:
            continue
        if norm in files:
            deleted.add(norm)
            continue
        prefix = norm if norm.endswith("/") else f"{norm}/"
        matched = [p for p in files if p.startswith(prefix)]
        if matched:
            deleted.update(matched)
        else:
            deleted.add(norm)
    return deleted


def _normalize_header_targets(path: str) -> tuple[str, str]:
    """Return (basename, repo-relative suffix) for include matching."""
    rel = path.removeprefix("src/").removeprefix("tools/simulation/")
    return PurePosixPath(path).name, rel


def find_surviving_includes(
    files: dict[str, str], deleted: set[str]
) -> dict[str, list[str]]:
    """Find surviving files that `#include` any deleted header/inc file."""
    orph = _orphans()
    deleted_headers = sorted(
        p for p in deleted if PurePosixPath(p).suffix in {".h", ".hpp", ".inc"}
    )
    if not deleted_headers:
        return {}
    by_name: dict[str, list[tuple[str, str]]] = defaultdict(list)
    for hdr in deleted_headers:
        name, rel = _normalize_header_targets(hdr)
        by_name[name].append((hdr, rel))
    hits: dict[str, list[str]] = defaultdict(list)
    for path, text in files.items():
        if path in deleted or path in SCAN_EXCLUDE:
            continue
        if PurePosixPath(path).suffix not in orph.INCLUDE_SUFFIXES:
            continue
        for norm in orph._normalized_includes(path, text):
            base = PurePosixPath(norm).name
            for hdr, rel in by_name.get(base, ()):
                if (
                    norm == hdr
                    or norm == rel
                    or norm.endswith("/" + rel)
                    or hdr.endswith("/" + norm)
                    or rel.endswith("/" + norm)
                ):
                    hits[hdr].append(path)
    return {k: sorted(set(v)) for k, v in sorted(hits.items())}


def find_deleted_local_includes(
    files: dict[str, str], deleted: set[str]
) -> dict[str, list[str]]:
    """Local repo headers `#include`d by deleted files (useful for capture recipes)."""
    orph = _orphans()
    repo_basenames: dict[str, list[str]] = defaultdict(list)
    for path in files:
        if PurePosixPath(path).suffix in {".h", ".hpp", ".inc"}:
            repo_basenames[PurePosixPath(path).name].append(path)
    out: dict[str, list[str]] = {}
    for path in sorted(deleted):
        text = files.get(path)
        if not text or PurePosixPath(path).suffix not in orph.INCLUDE_SUFFIXES:
            continue
        found: list[str] = []
        for norm in sorted(orph._normalized_includes(path, text)):
            base = PurePosixPath(norm).name
            if base not in repo_basenames or norm in deleted:
                continue
            candidates = [p for p in repo_basenames[base] if p not in deleted]
            exact = [p for p in candidates if p == norm or p.endswith("/" + norm)]
            chosen = exact or candidates
            if chosen:
                found.append(chosen[0])
        if found:
            out[path] = sorted(set(found))
    return out


def _enable_mask_cache() -> None:
    """Reuse the shared growth-inputs mask cache so Pygments lexing stays fast."""
    persist_repo_masks(ROOT)


def _deleted_path_patterns(deleted: set[str]) -> list[tuple[str, re.Pattern[str]]]:
    """Build search patterns matching surviving build/module refs to `deleted`."""
    patterns: list[tuple[str, re.Pattern[str]]] = []
    for path in sorted(deleted):
        p = PurePosixPath(path)
        tokens = [re.escape(path)]
        if p.suffix in {".cpp", ".c", ".cc", ".h", ".hpp", ".inc", ".sav", ".nut"}:
            tokens.append(rf"(?<![\w/.-]){re.escape(p.name)}(?![\w.-])")
        elif path.startswith("tools/simulation/") and p.suffix == ".py":
            tokens.append(rf"\b{re.escape(p.stem)}\.(?:adapter|native_probes)\b")
            tokens.append(rf"\bimport\s+{re.escape(p.stem)}\b")
        elif path.startswith("rust/") and p.suffix == ".rs" and p.stem != "mod":
            tokens.append(rf"\bmod\s+{re.escape(p.stem)}\b")
            tokens.append(rf"\b{re.escape(p.stem)}::")
        patterns.append((path, re.compile("|".join(tokens))))
    return patterns


def _cmake_matches_deleted(spath: str, dpath: str, text: str) -> bool:
    """Match repo-path or CMakeLists-parent-relative paths (e.g. `rust/foo.cpp`)."""
    sparent = PurePosixPath(spath).parent
    dp = PurePosixPath(dpath)
    candidates = [dpath]
    if dp.is_relative_to(sparent):
        candidates.append(dp.relative_to(sparent).as_posix())
    return any(
        re.search(rf"(?<![\w/.-]){re.escape(c)}(?![\w.-])", text) for c in candidates
    )


def _import_from_stems(node: ast.ImportFrom, in_sim: bool, stems: set[str]) -> set[str]:
    mod = node.module or ""
    if node.level > 0 and in_sim:
        found = {mod} if mod in stems else set()
        if not mod:
            found.update(a.name for a in node.names if a.name in stems)
        return found
    if mod in {"simulation", "tools.simulation"}:
        return {a.name for a in node.names if a.name in stems}
    mod_parts = mod.split(".")
    if len(mod_parts) >= 2 and mod_parts[-2] == "simulation" and mod_parts[-1] in stems:
        return {mod_parts[-1]}
    return set()


def _sim_module_imported_stems(spath: str, text: str, stems: set[str]) -> set[str]:
    """Return deleted `tools/simulation/<stem>.py` names imported by `spath`."""
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return set()
    in_sim = spath.startswith("tools/simulation/")
    found: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                parts = alias.name.split(".")
                if parts[-1] in stems and (len(parts) == 1 or "simulation" in parts):
                    found.add(parts[-1])
        elif isinstance(node, ast.ImportFrom):
            found.update(_import_from_stems(node, in_sim, stems))
    return found


def _scan_path_refs_in_file(
    spath: str,
    text: str,
    deleted: set[str],
    patterns: list[tuple[str, re.Pattern[str]]],
    sim_stems: dict[str, str],
) -> list[tuple[str, str]]:
    found: list[tuple[str, str]] = []
    if sim_stems and spath.startswith("tools/") and spath.endswith(".py"):
        for stem in _sim_module_imported_stems(spath, text, set(sim_stems)):
            found.append((sim_stems[stem], spath))
    if PurePosixPath(spath).name == "CMakeLists.txt":
        for dpath in sorted(deleted):
            if _cmake_matches_deleted(spath, dpath, text):
                found.append((dpath, spath))
        return found
    matched = [(dpath, pat) for dpath, pat in patterns if pat.search(text)]
    if not matched:
        return found
    suffix = PurePosixPath(spath).suffix
    searchable = (
        without_comments(text, spath, strings=(suffix == ".rs"))
        if suffix in {".rs", ".cpp", ".c", ".cc", ".h", ".hpp", ".inc", ".mm"}
        else text
    )
    for dpath, pat in matched:
        if pat.search(searchable):
            found.append((dpath, spath))
    return found


def find_surviving_path_refs(
    files: dict[str, str], deleted: set[str]
) -> dict[str, list[str]]:
    """Find surviving CMake/CI/Python/fixture/test references to deleted paths."""
    hits: dict[str, list[str]] = defaultdict(list)
    patterns = _deleted_path_patterns(deleted)
    sim_stems = {
        PurePosixPath(p).stem: p
        for p in deleted
        if p.startswith("tools/simulation/")
        and p.endswith(".py")
        and PurePosixPath(p).stem != "__init__"
    }
    for spath, text in files.items():
        if spath in deleted or spath in SCAN_EXCLUDE:
            continue
        if spath.startswith("migration/cleanup-records/") or spath.endswith(
            "-oracle.txt"
        ):
            continue
        for dpath, ref_path in _scan_path_refs_in_file(
            spath, text, deleted, patterns, sim_stems
        ):
            hits[dpath].append(ref_path)
    return {k: sorted(set(v)) for k, v in sorted(hits.items())}


def _cpp_tool_sources(files: dict[str, str]) -> dict[str, str]:
    """Comment-stripped C++/Python sources under src/ and tools/ (non-3rdparty)."""
    orph = _orphans()
    return {
        path: (
            text
            if path.endswith(".py")
            else re.sub(
                r"\bextern\s+(?=\w)", "", without_comments(text, path, strings=True)
            )
        )
        for path, text in files.items()
        if path.startswith(("src/", "tools/"))
        and PurePosixPath(path).suffix in orph.SOURCE_SUFFIXES
        and not path.startswith("src/3rdparty/")
        and path not in orph.OWN_FILES
        and path not in SCAN_EXCLUDE
    }


def _in_class_rust_wrappers(
    sources: dict[str, str],
) -> tuple[dict[str, tuple[str, str]], dict[str, list[tuple[int, int]]]]:
    """Map `method_name -> (path:line, export)` and header spans to blank."""
    orph = _orphans()
    wrappers: dict[str, tuple[str, str]] = {}
    head_spans: dict[str, list[tuple[int, int]]] = defaultdict(list)
    for path, src in sources.items():
        if (
            not path.startswith("src/")
            or path.startswith(orph.NO_FREE_DEFINITIONS)
            or PurePosixPath(path).suffix not in {".h", ".hpp"}
            or "openttd_rust_" not in src
        ):
            continue
        free_spans = [(s, e) for _, s, _, e in orph.free_definitions(src)]
        for match in IN_CLASS_METHOD.finditer(src):
            name = match.group(1)
            if name in orph.NOT_FUNCTIONS or name.startswith("openttd_rust_"):
                continue
            pos = match.start()
            if any(s <= pos < e for s, e in free_spans):
                continue
            end = orph.closing(src, match.end() - 1, "{", "}")
            if end < 0:
                continue
            body = src[match.end() : end]
            exp = re.search(r"\b(openttd_rust_\w+)\b", body)
            if exp:
                line = src.count("\n", 0, pos) + 1
                wrappers.setdefault(name, (f"{path}:{line}", exp.group(1)))
                head_spans[path].append((pos, match.end() - 1))
    return wrappers, head_spans


def _uncalled_in_class_wrappers(sources: dict[str, str]) -> dict[str, str]:
    """In-class header methods calling `openttd_rust_*` with zero callers."""
    orph = _orphans()
    wrappers, head_spans = _in_class_rust_wrappers(sources)
    if not wrappers:
        return {}
    names = set(wrappers)
    used: set[str] = set()
    for path, src in sources.items():
        sought = names.difference(used).intersection(orph.WORD.findall(src))
        if not sought:
            continue
        if path.endswith(".py"):
            for name in sought:
                if re.search(rf"\b{name}\s*\(", src):
                    used.add(name)
            continue
        cleaned = src
        for start, end in reversed(head_spans.get(path, ())):
            cleaned = cleaned[:start] + " " * (end - start) + cleaned[end:]
        for name, stmt in orph.statement_uses(cleaned, sought):
            if name not in used and not orph.declares(stmt, name):
                used.add(name)
    return {
        name: f"{where} ({exp})"
        for name, (where, exp) in sorted(wrappers.items())
        if name not in used
    }


def _find_used_globals(
    raw_files: dict[str, str],
    sources: dict[str, str],
    candidates: set[str],
    def_lines: dict[str, tuple[str, str]],
) -> set[str]:
    """Single-pass scan returning candidate global names used outside decls/defs."""
    orph = _orphans()
    used: set[str] = set()
    for path, src in sources.items():
        sought = candidates.difference(used).intersection(orph.WORD.findall(src))
        if not sought:
            continue
        raw_lines = raw_files.get(path, "").splitlines()
        for idx, line in enumerate(src.splitlines()):
            raw_line = raw_lines[idx] if idx < len(raw_lines) else line
            if EXTERN_DECL_LINE.match(raw_line):
                continue
            words = sought.intersection(orph.WORD.findall(line))
            if not words:
                continue
            for name in list(words):
                def_info = def_lines.get(name)
                if (
                    def_info is not None
                    and path == def_info[0]
                    and def_info[1] in line
                    and "=" in line
                ):
                    continue
                used.add(name)
                sought.discard(name)
            if not sought:
                break
    return used


def _uncalled_cpp_alias_globals(
    raw_files: dict[str, str], sources: dict[str, str]
) -> dict[str, str]:
    """C++ global aliases initialized from `openttd_rust_*` with zero uses."""
    aliases: dict[str, tuple[str, str, str]] = {}
    for path, src in sources.items():
        if not path.startswith("src/") or "openttd_rust_" not in src:
            continue
        for idx, line in enumerate(src.splitlines(), 1):
            if "openttd_rust_" not in line or "=" not in line:
                continue
            match = CPP_ALIAS_GLOBAL.match(line)
            if match:
                name, exp = match.group(1), match.group(2)
                aliases.setdefault(name, (path, f"{path}:{idx}", exp))
    if not aliases:
        return {}
    def_lines = {name: (path, exp) for name, (path, _, exp) in aliases.items()}
    used = _find_used_globals(raw_files, sources, set(aliases), def_lines)
    return {
        name: f"{where} ({exp})"
        for name, (_, where, exp) in sorted(aliases.items())
        if name not in used
    }


def _uncalled_rust_exported_statics(
    files: dict[str, str], sources: dict[str, str]
) -> dict[str, str]:
    """Rust `#[export_name]` / `#[no_mangle] static` symbols unused in C++."""
    exported: dict[str, str] = {}
    for path, text in files.items():
        if not (path.startswith("rust/") and path.endswith(".rs")):
            continue
        if "export_name" not in text and "no_mangle" not in text:
            continue
        stripped = "\n".join(
            "" if ln.lstrip().startswith("//") else ln for ln in text.splitlines()
        )
        for match in RUST_EXPORT_STATIC.finditer(stripped):
            sym = match.group(1)
            if sym.startswith("openttd_rust_"):
                continue
            line = stripped.count("\n", 0, match.start()) + 1
            exported.setdefault(sym, f"{path}:{line}")
        for match in RUST_NO_MANGLE_STATIC.finditer(stripped):
            sym = match.group(1)
            line = stripped.count("\n", 0, match.start()) + 1
            exported.setdefault(sym, f"{path}:{line}")
    if not exported:
        return {}
    used = _find_used_globals(files, sources, set(exported), {})
    return {sym: where for sym, where in sorted(exported.items()) if sym not in used}


def _uncalled_fixture_helpers(sources: dict[str, str]) -> dict[str, str]:
    """Free functions defined in `tools/simulation/*-fixture.hpp` with zero callers."""
    orph = _orphans()
    defined: dict[str, str] = {}
    for path, src in sources.items():
        if not (path.startswith("tools/simulation/") and path.endswith("-fixture.hpp")):
            continue
        for name, start, _, _ in orph.free_definitions(src):
            line = src.count("\n", 0, start) + 1
            defined.setdefault(name, f"{path}:{line}")
    if not defined:
        return {}
    used = orph.free_uses(sources, set(defined))
    return {name: where for name, where in sorted(defined.items()) if name not in used}


@dataclass(frozen=True)
class OrphanSnapshot:
    free_fns: dict[str, str]
    free_fn_exports: dict[str, str]
    member_exports: dict[str, str]
    in_class_wrappers: dict[str, str]
    cpp_aliases: dict[str, str]
    rust_statics: dict[str, str]
    fixture_helpers: dict[str, str]
    orphan_hits: set[str]
    unincluded: set[str]


def _orphan_snapshot(
    files: dict[str, str],
    stripped_cpp: dict[str, str],
    rust_exports: dict[str, set[str]],
) -> OrphanSnapshot:
    orph = _orphans()
    exports: set[str] = set()
    for p in files:
        if p in rust_exports:
            exports.update(rust_exports[p])
    prod_sources = {
        p: stripped_cpp[p]
        for p in files
        if p in stripped_cpp and p.startswith("src/") and not p.startswith("src/tests/")
    }
    prepared = orph._prepare_sources(exports, prod_sources)
    enforced = set(orph._scan_prepared(prepared, files))
    member_exports = {
        row.split(" | ")[1]: ", ".join(sorted(members))
        for row, members in orph._scan_prepared(prepared, files, broad=True).items()
        if row not in enforced
    }
    kept_text = files.get(orph.KEPT_FIXTURES, "")
    kept = orph.kept_fixtures(kept_text) if kept_text else ()
    orphan_hits = set(orph._scan_prepared(prepared, files, kept=kept))
    all_inc = {
        p: t
        for p, t in files.items()
        if p.startswith(("src/", "tools/"))
        and PurePosixPath(p).suffix in orph.INCLUDE_SUFFIXES
    }
    tool_sources = {p: stripped_cpp[p] for p in files if p in stripped_cpp}
    defined = orph.free_function_sites(tool_sources)
    used = orph.free_uses(tool_sources, set(defined))
    free_fns = {n: w for n, w in defined.items() if n not in used}
    held_free = {
        name: ", ".join(sorted(holders))
        for name, holders in orph.exports_held_by(tool_sources, set(free_fns)).items()
        if not orph.ENTRY_POINTS & set(holders)
    }
    return OrphanSnapshot(
        free_fns=orph.refused_uncalled(free_fns),
        free_fn_exports=held_free,
        member_exports=member_exports,
        in_class_wrappers=_uncalled_in_class_wrappers(tool_sources),
        cpp_aliases=_uncalled_cpp_alias_globals(files, tool_sources),
        rust_statics=_uncalled_rust_exported_statics(files, tool_sources),
        fixture_helpers=_uncalled_fixture_helpers(tool_sources),
        orphan_hits=orphan_hits,
        unincluded=orph.unincluded_headers(all_inc),
    )


def compute_orphan_delta(
    files: dict[str, str], deleted: set[str], retired_exports: set[str]
) -> dict[str, list[str]]:
    """Return ONLY new orphans/uncalled items introduced by deleting `deleted`."""
    orph = _orphans()
    stripped_cpp = _cpp_tool_sources(files)
    rust_exports: dict[str, set[str]] = {}
    for p, t in files.items():
        if p.startswith("rust/") and p.endswith(".rs") and "openttd_rust_" in t:
            rust_exports[p] = set(
                orph.RUST_EXPORT.findall(without_comments(t, p, strings=True))
            )
    before = _orphan_snapshot(files, stripped_cpp, rust_exports)
    remaining = {p: t for p, t in files.items() if p not in deleted}
    after_exports = {
        p: exps - retired_exports
        for p, exps in rust_exports.items()
        if p not in deleted
    }
    after = _orphan_snapshot(remaining, stripped_cpp, after_exports)
    delta: dict[str, list[str]] = {}
    pairs = (
        ("new uncalled C++ free functions", before.free_fns, after.free_fns),
        (
            "new exports held only by uncalled C++ free functions",
            before.free_fn_exports,
            after.free_fn_exports,
        ),
        (
            "new exports held only by uncalled C++ out-of-class members",
            before.member_exports,
            after.member_exports,
        ),
        (
            "new uncalled C++ in-class member wrappers calling Rust",
            before.in_class_wrappers,
            after.in_class_wrappers,
        ),
        (
            "new uncalled C++ alias globals backed by Rust exports",
            before.cpp_aliases,
            after.cpp_aliases,
        ),
        (
            "new uncalled Rust exported data statics",
            before.rust_statics,
            after.rust_statics,
        ),
        (
            "new uncalled fixture helpers in tools/simulation/*-fixture.hpp",
            before.fixture_helpers,
            after.fixture_helpers,
        ),
    )
    for label, old, new in pairs:
        added = [f"{k} | {new[k]}" for k in sorted(new.keys() - old.keys())]
        if added:
            delta[label] = added
    new_orphans = sorted(after.orphan_hits - before.orphan_hits)
    if new_orphans:
        delta["new orphan-exports / stale kept-fixture-exports violations"] = (
            new_orphans
        )
    new_uninc = sorted(after.unincluded - before.unincluded)
    if new_uninc:
        delta["new unincluded src/ headers"] = new_uninc
    return delta


def _scan_symbol_refs(files: dict[str, str], deleted: set[str], sym: str) -> list[str]:
    pat = re.compile(rf"(?<!\w){re.escape(sym)}(?!\w)")
    hits: list[str] = []
    for path, text in sorted(files.items()):
        if path in deleted or path in SCAN_EXCLUDE:
            continue
        if path.startswith("migration/cleanup-records/") or sym not in text:
            continue
        for idx, line in enumerate(text.splitlines(), 1):
            if pat.search(line):
                hits.append(f"{path}:{idx}: {line.strip()[:100]}")
                if len(hits) >= 40:
                    hits.append("... (truncated at 40 hits)")
                    return hits
    return hits


def find_symbol_refs(
    files: dict[str, str], deleted: set[str], symbols: list[str]
) -> dict[str, list[str]]:
    """Whole-word surviving references to retired symbols/exports across the repo."""
    out: dict[str, list[str]] = {}
    for sym in symbols:
        hits = _scan_symbol_refs(files, deleted, sym)
        if hits:
            out[sym] = hits
    return out


def _scenario_floor_warnings(files: dict[str, str], scen_set: set[str]) -> list[str]:
    warnings: list[str] = []
    floors = {
        "tools/simulation/memcheck.txt": MEMCHECK_FLOOR,
        "tools/simulation/memory-check.txt": MEMORY_CHECK_FLOOR,
    }
    for list_path, floor in floors.items():
        entries = [
            ln.strip()
            for ln in files.get(list_path, "").splitlines()
            if ln.strip() and not ln.lstrip().startswith("#")
        ]
        removed = [e for e in entries if e in scen_set]
        if removed and len(entries) - len(removed) < floor:
            remaining = len(entries) - len(removed)
            warnings.append(
                f"{list_path}: removing {len(removed)} drops count "
                f"{len(entries)} -> {remaining} (< {floor} floor)"
            )
    return warnings


def find_scenario_refs(
    files: dict[str, str], deleted: set[str], scenarios: list[str]
) -> tuple[dict[str, list[str]], list[str]]:
    """Surviving references to retired scenarios plus memcheck/memory-check floors."""
    if not scenarios:
        return {}, []
    refs: dict[str, list[str]] = defaultdict(list)
    scen_pats = {
        s: re.compile(rf"(?<![\w-]){re.escape(s)}(?![\w-])") for s in scenarios
    }
    timing_paths = {f"migration/ci-scenario-seconds/{s}.json": s for s in scenarios}
    for path, text in sorted(files.items()):
        if path in deleted or path in SCAN_EXCLUDE:
            continue
        if path in timing_paths:
            refs[timing_paths[path]].append(path)
            continue
        if not path.startswith(("tools/", ".github/")):
            continue
        for scen, pat in scen_pats.items():
            if scen in text and pat.search(text):
                refs[scen].append(path)
    return {k: sorted(set(v)) for k, v in sorted(refs.items())}, (
        _scenario_floor_warnings(files, set(scenarios))
    )


RUST_IMPL_HEAD = re.compile(
    r"^[ \t]*(?:unsafe[ \t]+)?impl(?:<[^>]*>)?[ \t]+(?:[^{]*?\bfor[ \t]+)?([A-Za-z_]\w*)\b"
)
RUST_MOD_BLOCK = re.compile(
    r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+([A-Za-z_]\w*)\b"
)


def _matches_qualifier(
    path: str, qualifier: str | None, active_impl: str | None, active_mods: list[str]
) -> bool:
    """Check whether an item matches an optional `Type::` or `mod::` qualifier."""
    if qualifier is None:
        return True
    if qualifier[0].isupper():
        return active_impl == qualifier
    parts = PurePosixPath(path).with_suffix("").parts
    return qualifier in parts or qualifier in active_mods


@dataclass
class _RustScope:
    depth: int
    impl_type: str | None
    mod_name: str | None
    cfgs: list[str]


def _pending_scope_from_line(
    line: str,
    pending_impl: str | None,
    pending_mod: str | None,
    pending_cfgs: list[str],
) -> tuple[str | None, str | None, list[str]]:
    """Detect `impl` or `mod` headers, including multi-line `where` clauses."""
    impl_m = RUST_IMPL_HEAD.match(line)
    if impl_m:
        return impl_m.group(1), None, pending_cfgs
    mod_m = RUST_MOD_BLOCK.match(line)
    if mod_m and not line.rstrip().endswith(";"):
        return None, mod_m.group(1), pending_cfgs
    return pending_impl, pending_mod, pending_cfgs


def _scan_rust_file_for_symbol(
    path: str, text: str, qualifier: str | None, target: str
) -> list[str]:
    lines = text.splitlines()
    file_cfgs = [ln.strip() for ln in lines[:40] if ln.strip().startswith("#![cfg(")]
    scopes: list[_RustScope] = []
    pending_cfgs: list[str] = []
    pending_impl: str | None = None
    pending_mod: str | None = None
    brace_depth = 0
    hits: list[str] = []
    for idx, line in enumerate(lines, 1):
        cfg_m = RUST_CFG_ATTR.match(line)
        if cfg_m:
            pending_cfgs.append(f"cfg({cfg_m.group(1)})")
            continue
        stripped = line.strip()
        if stripped.startswith(("#[", "///", "//")):
            continue
        pending_impl, pending_mod, pending_cfgs = _pending_scope_from_line(
            line, pending_impl, pending_mod, pending_cfgs
        )
        active_impl = next(
            (s.impl_type for s in reversed(scopes) if s.impl_type is not None), None
        )
        active_mods = [s.mod_name for s in scopes if s.mod_name is not None]
        item_m = RUST_ITEM_DEF.match(line)
        if (
            item_m
            and item_m.group(3) == target
            and _matches_qualifier(path, qualifier, active_impl, active_mods)
        ):
            vis = (item_m.group(1) or "private").strip()
            enclosing = [c for s in scopes for c in s.cfgs]
            cfgs = file_cfgs + enclosing + pending_cfgs
            cfg_str = f" [{', '.join(cfgs)}]" if cfgs else ""
            hits.append(f"{path}:{idx}: {vis} {item_m.group(2)} {target}{cfg_str}")
        opens, closes = line.count("{"), line.count("}")
        if opens > 0 and (pending_impl is not None or pending_mod is not None):
            scopes.append(
                _RustScope(brace_depth + 1, pending_impl, pending_mod, pending_cfgs)
            )
            pending_impl, pending_mod, pending_cfgs = None, None, []
        brace_depth += opens - closes
        while scopes and brace_depth < scopes[-1].depth:
            scopes.pop()
        if stripped and pending_impl is None and pending_mod is None:
            pending_cfgs = []
    return hits


def check_rust_symbols(
    files: dict[str, str], symbols: list[str]
) -> dict[str, list[str]]:
    """Report Rust definition sites, visibility, and enclosing `#[cfg(...)]`."""
    results: dict[str, list[str]] = {}
    for sym in symbols:
        qualifier, target = (
            (sym.rsplit("::", 1)[0].rsplit("::", 1)[-1], sym.rsplit("::", 1)[1])
            if "::" in sym
            else (None, sym)
        )
        hits: list[str] = []
        for path, text in sorted(files.items()):
            if not (path.startswith("rust/") and path.endswith(".rs")):
                continue
            if target not in text:
                continue
            if qualifier and qualifier[0].isupper() and qualifier not in text:
                continue
            hits.extend(_scan_rust_file_for_symbol(path, text, qualifier, target))
        results[sym] = hits
    return results


def _print_section(title: str, items: list[str]) -> None:
    print(f"\n== {title} ({len(items)}) ==")
    for item in items:
        print(f"  - {item}")


def _report_map(title: str, mapping: dict[str, list[str]], sep: str = " <- ") -> int:
    if not mapping:
        return 0
    lines = [f"{k}{sep}{', '.join(v)}" for k, v in mapping.items()]
    _print_section(title, lines)
    return len(lines)


def _report_extras(
    files: dict[str, str], deleted: set[str], args: argparse.Namespace
) -> int:
    issues = 0
    sym_list = list(args.retire_symbol) + list(args.retire_export)
    if sym_list:
        sym_refs = find_symbol_refs(files, deleted, sym_list)
        if sym_refs:
            lines = [f"{s}: {h}" for s, hs in sym_refs.items() for h in hs]
            _print_section("FAIL: surviving refs to retired symbols/exports", lines)
            issues += len(sym_refs)
    if args.retire_scenario:
        scen_refs, floor_warns = find_scenario_refs(
            files, deleted, args.retire_scenario
        )
        issues += _report_map("FAIL: surviving refs to retired scenarios", scen_refs)
        if floor_warns:
            _print_section("FAIL: scenario list floor warnings", floor_warns)
            issues += len(floor_warns)
    if args.check_symbol:
        checked = check_rust_symbols(files, args.check_symbol)
        lines: list[str] = []
        for sym, hits in checked.items():
            lines.extend(f"{sym} => {h}" for h in hits) if hits else lines.append(
                f"{sym} => NOT FOUND in rust/"
            )
            issues += 0 if hits else 1
        _print_section("Rust symbol visibility and #[cfg]", lines)
    return issues


def run_delete_check(args: argparse.Namespace) -> int:
    _enable_mask_cache()
    files = load_files(ROOT, args.ref)
    deleted = expand_deletions(files, args.delete)
    missing = sorted(p for p in deleted if p not in files)
    phys_lines = sum(len(files[p].splitlines()) for p in deleted if p in files)
    print(
        f"Plan check ({args.ref or 'working-tree'}): "
        f"{len(deleted) - len(missing)} deleted files ({phys_lines} physical lines)"
    )
    if missing:
        _print_section("Deleted paths not found in tracked tree", missing)
    _report_map(
        "Info: local headers included by deleted files",
        find_deleted_local_includes(files, deleted),
        sep=" -> ",
    )
    issues = _report_map(
        "FAIL: surviving #includes of deleted headers",
        find_surviving_includes(files, deleted),
    )
    issues += _report_map(
        "FAIL: surviving path/module refs to deleted files",
        find_surviving_path_refs(files, deleted),
    )
    retired_exports = set(args.retire_export)
    if deleted or retired_exports:
        for label, entries in compute_orphan_delta(
            files, deleted, retired_exports
        ).items():
            _print_section(f"FAIL: {label}", entries)
            issues += len(entries)
    issues += _report_extras(files, deleted, args)
    print(
        f"\nResult: {'CLEAN (0 findings)' if issues == 0 else f'{issues} finding(s)'}"
    )
    return 1 if issues else 0


def _summarize_pats_and_ngrf(
    chunks: Mapping[str, object], savegame: ModuleType
) -> tuple[list[str], list[str]]:
    lines: list[str] = []
    advisories: list[str] = []
    if "PATS" in chunks:
        pats = next(iter(savegame.rows(chunks, "PATS").values()), {})
        picked = {k: pats[k] for k in PATS_KEYS if k in pats}
        lines.append("  PATS: " + ", ".join(f"{k}={v}" for k, v in picked.items()))
        cpl = picked.get("construction.command_pause_level")
        if isinstance(cpl, int) and cpl < 3:
            advisories.append(
                f"command_pause_level={cpl} blocks paused build/loan/town commands "
                "(override in scenario or unpause)"
            )
        if picked.get("economy.type") == 1:
            advisories.append(
                "economy.type=1 (smooth economy can bump 0 rates at month end)"
            )
    ngrf = savegame.rows(chunks, "NGRF") if "NGRF" in chunks else {}
    lines.append(f"  NGRF: {len(ngrf)} entries")
    if len(ngrf) == 0:
        advisories.append("NGRF=0 (no NewGRF trams, custom refits, or aircraft range)")
    else:
        advisories.append(
            f"NGRF={len(ngrf)} (gui.py needs content=... matching world_specs.WORLDS "
            "or original enters PauseMode::Error)"
        )
    return lines, advisories


def _summarize_entities(
    chunks: Mapping[str, object], savegame: ModuleType
) -> tuple[list[str], list[str]]:
    lines: list[str] = []
    advisories: list[str] = []
    if "PLYR" in chunks:
        plyr = savegame.rows(chunks, "PLYR")
        desc = [
            f"[{i}] is_ai={r.get('is_ai')} money={r.get('money')} "
            f"hq={r.get('location_of_HQ')}"
            for i, r in sorted(plyr.items())
        ]
        lines.append(f"  PLYR ({len(plyr)}): " + "; ".join(desc))
        if 0 in plyr and plyr[0].get("is_ai") == 1:
            advisories.append(
                "PLYR[0] is AI (company 0 is not an empty human slot; "
                "IsLocalCompany/human edits need human company or patch)"
            )
    if "VEHS" in chunks:
        vehs = savegame.rows(chunks, "VEHS")
        by_type: dict[int, int] = defaultdict(int)
        late = 0
        for row in vehs.values():
            vtype = row.get("type")
            if isinstance(vtype, int):
                by_type[vtype] += 1
            if any(
                k.endswith("lateness_counter") and isinstance(v, int) and v != 0
                for k, v in row.items()
            ):
                late += 1
        lines.append(
            f"  VEHS ({len(vehs)}): by_type={dict(sorted(by_type.items()))}, "
            f"nonzero_lateness={late}"
        )
    if "STNN" in chunks:
        stnn = savegame.rows(chunks, "STNN")
        loading = [
            int(x)
            for row in stnn.values()
            if isinstance(row.get("normal[0]/loading_vehicles"), (list, tuple))
            for x in row["normal[0]/loading_vehicles"]
        ]
        suffix = "..." if len(loading) > 20 else ""
        lines.append(f"  STNN ({len(stnn)}): loading_vehicles={loading[:20]}{suffix}")
        if loading:
            advisories.append(
                f"{len(loading)} vehicle(s) currently mid-load in STNN.loading_vehicles "
                "(do not patch their orders alone)"
            )
    if "LGRP" in chunks:
        lgrp = savegame.rows(chunks, "LGRP")
        cargoes = sorted({int(r["cargo"]) for r in lgrp.values() if "cargo" in r})
        lines.append(f"  LGRP ({len(lgrp)}): cargoes={cargoes}")
    return lines, advisories


def _safe_rows(
    chunks: Mapping[str, object], savegame: ModuleType, cid: str
) -> dict[int, dict[str, object]] | None:
    if cid not in chunks:
        return None
    try:
        return savegame.rows(chunks, cid)
    except (RuntimeError, ValueError, KeyError):
        return None


def summarize_save(path: Path) -> str:
    """Decode a `.sav` file and format planning-relevant state and advisories."""
    from simulation import savegame

    try:
        chunks = savegame.parse_save(
            savegame.uncompressed(path.read_bytes()), str(path)
        )
    except (RuntimeError, ValueError, savegame.Corrupt) as err:
        return f"=== {path} ===\n  Unreadable save ({err})"
    lines = [f"=== {path} ==="]
    maps_rows = _safe_rows(chunks, savegame, "MAPS")
    maps = next(iter(maps_rows.values()), {}) if maps_rows else {}
    maph_raw = chunks.get("MAPH", {}).get("raw", b"")
    max_h = max(maph_raw) if maph_raw else None
    lines.append(
        f"  Map: {maps.get('dim_x', '?')}x{maps.get('dim_y', '?')}, "
        f"MAPH max_height={max_h}"
    )
    date_rows = _safe_rows(chunks, savegame, "DATE")
    if date_rows:
        date = next(iter(date_rows.values()), {})
        lines.append(
            f"  Date: raw={date.get('date')} ticks={date.get('tick_counter')} "
            f"pause_mode={date.get('pause_mode')}"
        )
    if maps_rows is None and "MAPS" in chunks:
        lines.append(
            "  Advisories:\n    ! Pre-table save format (table-chunk decoding skipped)"
        )
        return "\n".join(lines)
    p_lines, p_adv = _summarize_pats_and_ngrf(chunks, savegame)
    e_lines, e_adv = _summarize_entities(chunks, savegame)
    lines.extend(p_lines)
    lines.extend(e_lines)
    advisories = p_adv + e_adv
    if advisories:
        lines.append("  Advisories:")
        lines.extend(f"    ! {a}" for a in advisories)
    return "\n".join(lines)


def run_save_check(args: argparse.Namespace) -> int:
    rc = 0
    for raw in args.saves:
        path = Path(raw)
        if not path.is_file():
            alt = ROOT / raw
            if alt.is_file():
                path = alt
            else:
                print(f"ERROR: save not found: {raw}", file=sys.stderr)
                rc = 1
                continue
        print(summarize_save(path))
    return rc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_del = sub.add_parser("delete", help="Simulate file/symbol/scenario deletions.")
    p_del.add_argument("--delete", nargs="+", action="extend", default=[])
    p_del.add_argument("--retire-symbol", nargs="+", action="extend", default=[])
    p_del.add_argument("--retire-export", nargs="+", action="extend", default=[])
    p_del.add_argument("--retire-scenario", nargs="+", action="extend", default=[])
    p_del.add_argument("--check-symbol", nargs="+", action="extend", default=[])
    p_del.add_argument(
        "--ref", default=None, help="Git revision (default: working tree)"
    )

    p_sav = sub.add_parser("save", help="Summarize `.sav` files for scenario plans.")
    p_sav.add_argument("saves", nargs="+")

    args = parser.parse_args(argv)
    if args.cmd == "delete":
        return run_delete_check(args)
    return run_save_check(args)


if __name__ == "__main__":
    raise SystemExit(main())
