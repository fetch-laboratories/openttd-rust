#!/usr/bin/env python3
"""Compile every comparison probe, and build every runtime adapter and scenario probe; run nothing (#923).

    python3 tools/compile-check.py --base origin/rust-migration

Preflight runs this. It needs this worktree's configured `build-rust` for the
compiler and each adapter's compile command, and never configures one: without
it, it prints a notice and passes. It also passes, with a notice, when the
change since the base touches no shared header, generated ABI input, probe,
runtime adapter, game source or Rust source. Each comparison runs with
PROBE_COMPILE_ONLY set and generated ABI headers fresh from
`tools/generate-abi.py`, so `probe` compiles every variant for syntax only and
each comparison skips its runs (`probe.RUN`). Each runtime adapter is built as
CI's "Freeze runtime and scenario adapters" step builds it: compiled and linked
against both games' built objects, the candidate's `build-rust` and the
reference build, with no debug info, then deleted (#1072). Against the pinned
reference, whose objects never change, an adapter links only when a harness
source under tools/simulation/ changed, and is otherwise compiled for syntax.
Each probe a scenario compiles while it runs, such as aircraft's range probe,
is built the same way through its family's `probes()`, against the candidate,
and deleted unrun (#1104). When the fresh ABI headers differ from the build's,
each candidate adapter and scenario probe also compiles for syntax against the
fresh ones. An adapter's missing input
fails the check; only a comparison's is a named skip. A console that only the candidate's
headers declare, or that calls a definition the change removed, fails here as
it would on CI. A link reads the build as it is, so the check names any changed
source newer than the candidate game: build again before trusting that result. Where `clang++` is installed, the build's compiles of
fork sources under tools/ and src/tests/ that read a touched file also run
through `clang++ -fsyntax-only -Wmissing-field-initializers` with the build's
other flags (#933); any Clang diagnostic there fails the check, as CI's Clang
annotation check would. When the change removes an `#include` from a header
under src/, every source whose own text has a condition on an option of CI's
Dedicated job also compiles for syntax with those options (#1357), before
`native` runs that job (#1573). Sources that see the options only through a
header are too many to compile here, so only CI finds an error in one.
A warning in a changed file under src/ of a kind that MSVC reports too fails the
check, since CI's annotation check fails on MSVC's (#1553). The warnings are the
build's own: its cache replays each compile (`warning_pass`), so build first.
Where `ccache` is installed, every compile but no link
runs through it, in a cache of the check's own (`probe.cached`, #1350), so a
repeat compiles only what changed; the `built in`, `Dedicated options` and
`Clang pass` lines count their hits and misses. Each child refuses to start any program but a compiler or
a read of the repository and build, and a refusal fails the check.
"""

import argparse
import fcntl
import filecmp
import json
import os
import re
import runpy
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from collections.abc import Collection, Generator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path

import probe
from validation_execution import workers

import migration

ROOT = migration.ROOT
BUILD = ROOT / "build-rust"
OUT = migration.LOCAL / "preflight/compile-check"
# Shared C++ headers, probe and adapter fixtures, and the drivers that build them.
INPUTS = re.compile(
    r"^(src/.*\.(h|hpp|inc)|tools/(probe|generate-abi)\.py|tools/[^/]*-comparison\.py"
    r"|tools/(migration|simulation)/.*\.(c|cpp|h|hpp|inc|py))$"
)
# Inputs that can change the standalone comparison scripts (`tools/*-comparison.py`).
COMPARISON_INPUTS = re.compile(
    r"^(src/.*\.(h|hpp|inc)|tools/(probe|generate-abi)\.py|tools/[^/]*-comparison\.py"
    r"|tools/migration/.*\.(c|cpp|h|hpp|inc|py)|tools/simulation/.*\.(h|hpp|inc))$"
)
# Definitions an adapter links against: a removed one breaks the link with no
# header changed, as engines-console.cpp's own declaration did on #1056 (#1072).
DEFINITIONS = re.compile(r"^(src/(?!tests/).*\.(c|cpp)|rust/.*\.rs)$")
ROLES = ("candidate", "reference")
# The reference game is pinned, so its objects never change: only a changed
# harness source can newly break an adapter's link against it. Pure scenario
# scripts under tools/simulation/*.py cannot break unrelated adapters (#1798).
HARNESS = re.compile(r"^tools/simulation/")
HARNESS_SHARED = re.compile(
    r"^tools/simulation/(?:.*\.(?:c|cpp|h|hpp|inc)"
    r"|(?:console_adapter|gui_network|multiplayer|registry|core|models|runtime|continuation|game)\.py)$"
)
SIM_MODULE = re.compile(r"^tools/simulation/([^/]+)\.py$")
HEADER = re.compile(r"^src/.*\.(h|hpp|inc)$")
REMOVED_INCLUDE = re.compile(r"^-\s*#\s*include\b", re.M)
# What CI's Dedicated job defines (.github/workflows/ci-build.yml).
DEDICATED = ("RANDOM_DEBUG", "DEDICATED")
DEDICATED_CONDITION = re.compile(
    rf"^[ \t]*#[ \t]*(el)?if(n?def)?\b(\\\n|.)*\b({'|'.join(DEDICATED)})\b", re.M
)
COMPILE_ONLY = ", compile only"
FAILED = 3


def changed(base: str) -> list[str]:
    merge_base = migration.git("merge-base", base, "HEAD")
    # The working tree against the merge base: committed and uncommitted changes.
    return migration.git("diff", "--name-only", merge_base, "--").splitlines()


def include_removed(base: str, paths: list[str]) -> bool:
    """Whether the change removes an `#include` line from a header under src/."""
    headers = [path for path in paths if HEADER.match(path)]
    if not headers:
        return False
    merge_base = migration.git("merge-base", base, "HEAD", cwd=ROOT)
    diff = migration.git("diff", "-U0", merge_base, "--", *headers, cwd=ROOT)
    return bool(REMOVED_INCLUDE.search(diff))


def generated_abi_changed(fresh: Path) -> list[str]:
    """Headers the current Rust declarations generate unlike the build's."""
    shutil.rmtree(fresh, ignore_errors=True)
    subprocess.run(
        [sys.executable, str(ROOT / "tools/generate-abi.py"), str(fresh)], check=True
    )
    built = BUILD / "generated-abi"
    if not built.is_dir():
        return ["(no generated-abi in build-rust)"]
    comparison = filecmp.dircmp(fresh, built)
    common = comparison.common_files
    differ = filecmp.cmpfiles(fresh, built, common, shallow=False)[1]
    return comparison.left_only + comparison.right_only + differ


def configured() -> bool:
    """Whether this worktree has a configured build-rust for the check to read."""
    return (BUILD / "CMakeCache.txt").is_file() and (
        BUILD / "compile_commands.json"
    ).is_file()


def base_merge(base: str) -> tuple[int, str] | None:
    """The newest first-parent merge since the merge base whose second parent
    is on base (base_update's test), as (commit time, short SHA), or None."""
    merge_base = migration.git("merge-base", base, "HEAD", cwd=ROOT)
    listed = migration.git(
        "log", "--first-parent", "--merges", "--format=%ct %h %P",
        f"{merge_base}..HEAD", cwd=ROOT,
    )  # fmt: skip
    for line in listed.splitlines():
        when, sha, *parents = line.split()
        # base_update takes only a two-parent merge for a base update.
        if len(parents) != 2:
            continue
        second = parents[1]
        on_base = subprocess.run(
            ["git", "merge-base", "--is-ancestor", second, base],
            cwd=ROOT,
            capture_output=True,
            check=False,
        )
        if on_base.returncode == 0:
            return int(when), sha
    return None


def _missing_build_outputs() -> list[str]:
    """Build archive or compiled objects listed in compile_commands.json missing on disk."""
    missing: list[str] = []
    try:
        archive = Path(migration.rust_configuration(BUILD)["archive"])
        if not archive.is_file():
            missing.append(
                str(archive.relative_to(ROOT))
                if archive.is_relative_to(ROOT)
                else str(archive)
            )
    except (OSError, ValueError, KeyError, RuntimeError):
        pass
    try:
        entries = json.loads((BUILD / "compile_commands.json").read_text())
    except (OSError, ValueError):
        return missing
    for entry in entries:
        output = entry.get("output")
        if not output:
            continue
        path = Path(output)
        if not path.is_absolute():
            path = Path(entry.get("directory", BUILD)) / path
        if not path.is_file():
            missing.append(output)
            if len(missing) >= 3:
                break
    return missing


def stale_build(base: str) -> str:
    """Why build-rust predates this tree's base or is incomplete, or nothing (#1170).

    A partial/interrupted build missing its archive or listed object files
    cannot link adapters cleanly (e720358b98). A base merge newer than the
    candidate game, with the build's generated ABI unlike the tree's, leaves
    the adapters to compile and link against the pre-merge build: on 2026-12-08
    to 10, 8 of the 20 first runs after such a merge failed this check after
    273 to 1041 s and passed on the same head once built. Any other state,
    including an unconfigured build, is left to the check.
    """
    game = BUILD / "openttd-rust"
    if not configured() or not game.is_file():
        return ""
    if missing := _missing_build_outputs():
        return (
            f"build-rust is incomplete (missing {missing[0]}"
            + (f" and {len(missing) - 1} more" if len(missing) > 1 else "")
            + "). Run python3 tools/migration.py build, then preflight again"
        )
    merge = base_merge(base)
    if merge is None or merge[0] <= game.stat().st_mtime:
        return ""
    with tempfile.TemporaryDirectory() as directory:
        differ = generated_abi_changed(Path(directory) / "generated-abi")
    if not differ:
        return ""
    return (
        f"build-rust predates the base merge {merge[1]}, and "
        f"{len(differ)} of its generated ABI headers, such as {differ[0]}, differ "
        "from this tree's, so the adapters would compile and link against the "
        "old build. Run python3 tools/migration.py build, then preflight again"
    )


# Comparisons that compile no fixture: they run built tools or Rust tests only.
NO_FIXTURE = {"generator-comparison"}
# The only programs a child may start: compilers and linkers, and reads of the
# repository and build (git show, nm of built objects, ninja -t commands).
ALLOWED = re.compile(r"^((c|g|clang)\+\+|gcc|cc|clang|git|nm|ninja)(-[0-9.]+)?$")
COMPILERS = re.compile(r"^((c|g|clang)\+\+|gcc|cc|clang)(-[0-9.]+)?$")
RAN = 4
# A comparison stopped at a generated input no compile-only step writes (#933).
MISSING = 5


def comparisons() -> list[Path]:
    """Comparison scripts that compile a fixture through probe."""
    return [
        path
        for path in sorted((ROOT / "tools").glob("*-comparison.py"))
        if path.stem not in NO_FIXTURE
        and re.search(r"\bprobe\.(compile|compare)\(", path.read_text())
    ]


def allowed(argv: list[str]) -> bool:
    """Whether a compile-only check may start this command: ccache only to run
    a compiler, and ninja only for its read-only tools."""
    program = Path(argv[0]).name if argv else ""
    if program == "ccache":
        return bool(argv[1:]) and bool(COMPILERS.match(Path(argv[1]).name))
    if program.startswith("ninja") and "-t" not in argv:
        return False
    return bool(ALLOWED.match(program))


def guard() -> None:
    """Refuse to start any program a compile-only check must not run (#923)."""

    def audit(event: str, arguments: tuple[object, ...]) -> None:
        if event in ("os.system", "os.exec"):
            raise SystemExit(RAN)
        if event != "subprocess.Popen":
            return
        argv = arguments[1]
        argv = [argv] if isinstance(argv, (str, bytes, os.PathLike)) else argv
        argv = [str(part) for part in argv] if isinstance(argv, list | tuple) else []
        if not allowed(argv):
            print(f"compile-only: refused to run {argv[:1]}", file=sys.stderr)
            raise SystemExit(RAN)

    sys.addaudithook(audit)


def build_of(role: str) -> Path:
    return BUILD if role == "candidate" else migration.REFERENCE_BUILD


def _registry_unpatched(function: object, expected: str) -> bool:
    return (
        getattr(function, "__module__", "") == "simulation.registry"
        and getattr(function, "__qualname__", "") == expected
    )


def build_adapter(adapter: str, role: str) -> None:
    """One adapter compiled and linked against one game, as CI freezes it (#1072)."""
    from simulation import registry

    if _registry_unpatched(registry.adapter_modules, "adapter_modules"):
        module = registry.adapter_module(adapter)
    else:
        names = registry.adapter_modules()
        (module,) = [m for m in names if m.__name__.rsplit(".", 1)[-1] == adapter]
    # A compile-only build of the same adapter can run beside its link.
    mode = "compile-only" if os.environ.get("PROBE_COMPILE_ONLY") else "linked"
    folder = OUT / "adapters" / role / mode / adapter
    shutil.rmtree(folder, ignore_errors=True)
    lock = (
        migration.candidate_lock(BUILD, shared=True)
        if role == "candidate"
        else migration.reference_lock(shared=True)
    )
    with lock:
        module.adapter(build_of(role), folder, migration.environment())
    # A linked adapter is a whole game, hundreds of megabytes: keep none.
    shutil.rmtree(folder, ignore_errors=True)


def build_probes(family: str) -> None:
    """One family's scenario probes compiled and linked against the candidate,
    as its scenario compiles them on CI, and deleted unrun (#1104)."""
    from simulation import registry

    if _registry_unpatched(registry.probe_modules, "probe_modules"):
        module = registry.probe_module(family)
    else:
        (module,) = [
            m
            for m in registry.probe_modules()
            if m.__name__.rsplit(".", 1)[-1] == family
        ]
    mode = "compile-only" if os.environ.get("PROBE_COMPILE_ONLY") else "linked"
    folder = OUT / "probes" / mode / family
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    try:
        # The environment check() chose for this job: a compile-only job's CPATH
        # names the fresh ABI headers, which environment() would put the
        # build's before again.
        with migration.candidate_lock(BUILD, shared=True):
            module.probes(BUILD, folder, dict(os.environ))
    except (subprocess.CalledProcessError, SystemExit):
        # A failed compile, linked or compile only (probe.COMPILE_FAILED), keeps
        # its compiler's output in a log in the probe's folder.
        for log in sorted(folder.rglob("*.log")):
            print(f"{log}:\n{log.read_text(errors='replace')}", file=sys.stderr)
        raise
    shutil.rmtree(folder, ignore_errors=True)


def child(
    comparison: str | None,
    adapter: str | None,
    role: str = "candidate",
    probes: str | None = None,
) -> int:
    """One comparison's compiles, one adapter's build or one family's scenario
    probes, with every other program refused."""
    guard()
    try:
        if comparison:
            sys.argv = [comparison]
            # Under the shared lock, as adapters and probes build: a concurrent
            # build must not replace the archive a comparison links (#1221).
            with migration.candidate_lock(BUILD, shared=True):
                runpy.run_path(comparison, run_name="__main__")
        elif probes:
            build_probes(probes)
        else:
            build_adapter(str(adapter), role)
    except subprocess.CalledProcessError as error:
        print(f"compile-only: {error}", file=sys.stderr)
        return FAILED
    except FileNotFoundError as error:
        print(f"compile-only: stopped at {error.filename}", file=sys.stderr)
        # Only a comparison reads inputs a full run generates; an adapter's
        # or scenario probe's inputs all come from a build, as on CI.
        return MISSING if comparison else FAILED
    return 0


def jobs(
    probes: bool,
    roles: tuple[str, ...],
    link_reference: bool | Collection[str] = True,
    fresh_candidate: bool = False,
    only: Collection[str] | None = None,
) -> list[tuple[str, list[str]]]:
    """Each family's scenario probes, against the candidate; comparison compiles
    when ``probes``; then each adapter's build per role: the reference's compiled
    only, unless ``link_reference`` (True for all, or the named adapters), and
    the candidate's, like the probes, also compiled against the fresh ABI when
    ``fresh_candidate``. When ``only`` is given, restrict probes and adapters to
    those module names."""
    from simulation import registry

    python = sys.executable
    listed = []
    # Scenario probes first: clocks' compiles run in turn, so queued last they
    # would end the pool alone.
    for module in registry.probe_modules():
        name = module.__name__.rsplit(".", 1)[-1]
        if only is not None and name not in only:
            continue
        command = [python, __file__, "--probes", name]
        listed.append((f"probes {name}", command))
        if fresh_candidate:
            listed.append((f"probes {name}{COMPILE_ONLY}", command))
    listed += [
        (path.stem, [python, __file__, "--comparison", str(path)])
        for path in (comparisons() if probes else [])
    ]
    for module in registry.adapter_modules():
        name = module.__name__.rsplit(".", 1)[-1]
        if only is not None and name not in only:
            continue
        link_ref = (
            link_reference
            if isinstance(link_reference, bool)
            else name in link_reference
        )
        for role in roles:
            command = [python, __file__, "--adapter", name, "--role", role]
            only_compile = role == "reference" and not link_ref
            listed.append(
                (f"adapter {name} {role}{COMPILE_ONLY * only_compile}", command)
            )
            if role == "candidate" and fresh_candidate:
                listed.append((f"adapter {name} candidate{COMPILE_ONLY}", command))
    return listed


def adapter_job(name: str) -> bool:
    """An adapter or scenario probe build that links, so runs with the build's
    own environment."""
    return name.startswith(("adapter ", "probes ")) and not name.endswith(COMPILE_ONLY)


def newer_than_build(paths: list[str]) -> list[str]:
    """Changed sources edited after the candidate game was last linked."""
    game = BUILD / "openttd-rust"
    if not game.is_file():
        return []
    built = game.stat().st_mtime
    sources = [
        ROOT / path for path in paths if DEFINITIONS.match(path) or INPUTS.match(path)
    ]
    return [
        str(path.relative_to(ROOT))
        for path in sources
        if path.is_file() and path.stat().st_mtime > built
    ]


# The scratch tree's lock, which each child holds open too (exclusive()).
HELD: list[int] = []


def _run_queued_compile(
    name: str,
    argv: list[str],
    cwd: str | None,
    log: Path,
    env: dict[str, str],
) -> tuple[str, int, Path]:
    if not allowed(argv):
        log.write_text(f"compile-only: refused to run {argv[:1]}\n")
        return name, RAN, log
    with migration.candidate_lock(BUILD, shared=True), log.open("wb") as handle:
        code = subprocess.run(
            argv,
            cwd=cwd or ROOT,
            env=env,
            stdout=handle,
            stderr=subprocess.STDOUT,
            pass_fds=tuple(HELD),
        ).returncode
    return name, FAILED if code else 0, log


def _collect_comparisons(
    listed: list[tuple[str, list[str]]], env: dict[str, str]
) -> tuple[
    list[tuple[str, int, Path]],
    list[tuple[str, list[str], str | None, Path]],
    list[tuple[str, list[str]]],
]:
    """Run comparison scripts in queue-collection mode, returning their verdicts,
    unique queued `-fsyntax-only` compiles, and the remaining direct jobs."""
    queues = OUT / "queues"
    queues.mkdir(parents=True, exist_ok=True)
    comparison_jobs = [job for job in listed if "--comparison" in job[1]]
    direct_jobs = [job for job in listed if "--comparison" not in job[1]]
    early_results: list[tuple[str, int, Path]] = []
    queued: list[tuple[str, list[str], str | None, Path]] = []
    seen: set[tuple[tuple[str, ...], str | None]] = set()
    for name, command in comparison_jobs:
        queue_file = queues / f"{name}.jsonl"
        queue_file.unlink(missing_ok=True)
        job_env = env | {"PROBE_COMPILE_QUEUE": str(queue_file)}
        result = run(name, command, job_env)
        if result[1] != 0:
            early_results.append(result)
        if not queue_file.is_file():
            continue
        for index, line in enumerate(queue_file.read_text().splitlines()):
            entry = json.loads(line)
            argv = [str(part) for part in entry["argv"]]
            cwd = entry["cwd"]
            key = (tuple(argv), cwd)
            if key in seen:
                continue
            seen.add(key)
            source_arg = next(
                (a for a in reversed(argv) if a.endswith(probe.SOURCE_SUFFIXES)),
                argv[-1] if argv else str(index),
            )
            unit = Path(source_arg).name
            queued.append((f"{name} [{index}:{unit}]", argv, cwd, Path(entry["log"])))
    return early_results, queued, direct_jobs


def run(name: str, command: list[str], env: dict[str, str]) -> tuple[str, int, Path]:
    log = OUT / "logs" / f"{name.replace(' ', '-')}.log"
    with log.open("w") as handle:
        code = subprocess.run(
            command,
            cwd=ROOT,
            env=env,
            stdout=handle,
            stderr=subprocess.STDOUT,
            pass_fds=tuple(HELD),
        ).returncode
    return name, code, log


DIAGNOSTIC = re.compile(r"^\S+:\d+:\d+: (warning|(fatal )?error): ")
# CompileFlags.cmake gives these to GCC only; clang++ rejects or inverts them.
GCC_ONLY = {"-flifetime-dse=1", "-Wno-redundant-move"}


def diagnosed(
    command: list[str],
    entry: dict[str, str],
    env: dict[str, str] | None,
    listings: dict[Path, probe.Listing] | None,
) -> tuple[bool, list[str]]:
    """Whether one syntax-only compile passed, and its diagnostics."""
    directory = Path(entry["directory"])
    command, env = probe.cached(command, env or dict(os.environ), directory, listings)
    result = subprocess.run(
        command, cwd=directory, env=env, capture_output=True, text=True
    )
    lines = result.stderr.splitlines()
    found = [line for line in lines if DIAGNOSTIC.match(line)]
    if result.returncode and not found:
        # A failure without a source line, such as ccache's own, is no clean compile.
        reason = lines[-1] if lines else "no output"
        found = [f"{entry['file']}: exit {result.returncode}: {reason}"]
    return not result.returncode, found


def dedicated_sources() -> list[dict[str, str]]:
    """The build's compiles whose source has a condition on a Dedicated option,
    without a source deleted since the build was configured."""
    return [
        entry
        for entry in json.loads((BUILD / "compile_commands.json").read_text())
        if Path(entry["file"]).resolve().is_relative_to(ROOT / "src")
        and Path(entry["file"]).is_file()
        and DEDICATED_CONDITION.search(Path(entry["file"]).read_text())
    ]


def dedicated(
    entry: dict[str, str],
    fresh: Path,
    env: dict[str, str],
    listings: dict[Path, probe.Listing],
) -> list[str]:
    """The errors of one build compile with the Dedicated job's options, by the
    build's own compiler; a compile that passes with warnings has none."""
    argv = probe.compile_only(shlex.split(entry["command"]), str(fresh)) or []
    command = [*argv, *(f"-D{option}" for option in DEDICATED)]
    passed, found = diagnosed(command, entry, env, listings)
    source = Path(entry["file"]).resolve().relative_to(ROOT)
    return [] if passed else [f"{source}: {line}" for line in found]


def dedicated_pass(fresh: Path, env: dict[str, str]) -> bool:
    """Whether every source with a condition on a Dedicated option compiles
    with those options (#1357)."""
    statistics = OUT / "dedicated-ccache.log"
    statistics.unlink(missing_ok=True)
    env = env | {"CCACHE_STATSLOG": str(statistics)}
    started = time.monotonic()
    entries = dedicated_sources()
    listings: dict[Path, probe.Listing] = {}
    with ThreadPoolExecutor(workers()) as pool:
        results = list(
            pool.map(lambda entry: dedicated(entry, fresh, env, listings), entries)
        )
    for line in (line for lines in results for line in lines):
        print(f"FAIL Dedicated options: {line}")
    failed = sum(map(bool, results))
    elapsed = time.monotonic() - started
    print(
        f"Dedicated options: {len(entries) - failed}/{len(entries)} sources compiled "
        f"in {elapsed:.0f}s{cache_use(statistics)}"
    )
    return not failed


def clang(
    entry: dict[str, str],
    fresh: Path,
    touched: set[Path],
    env: dict[str, str] | None = None,
    listings: dict[Path, probe.Listing] | None = None,
) -> list[str] | None:
    """Clang's diagnostics for one build compile, or None when it reads no touched file."""
    argv = probe.compile_only(shlex.split(entry["command"]), str(fresh)) or []
    source = Path(entry["file"]).resolve().relative_to(ROOT)
    stem = OUT / "clang" / str(source).replace("/", "-")
    command = ["clang++", *(a for a in argv[1:] if a not in GCC_ONLY)]
    directory = Path(entry["directory"])
    # Preprocessing alone lists what the compile reads, at a fraction of its cost.
    depends = [*command, "-M", "-MF", f"{stem}.d"]
    if subprocess.run(depends, cwd=directory, capture_output=True).returncode:
        return [f"{entry['file']}: clang++ could not preprocess it"]
    read = Path(f"{stem}.d").read_text().replace("\\\n", " ").split()[1:]
    if not touched & {(directory / path).resolve() for path in read}:
        return None
    extra = ["-Wmissing-field-initializers", "-Wno-unknown-warning-option"]
    return diagnosed([*command, *extra], entry, env, listings)[1]


def clang_pass(
    touched: set[Path], fresh: Path, env: dict[str, str] | None = None
) -> tuple[list[str], int, int]:
    """Diagnostics, compiles checked and fork compiles listed (#933)."""
    fork = [
        entry
        for entry in json.loads((BUILD / "compile_commands.json").read_text())
        if Path(entry["file"]).resolve().is_relative_to(ROOT / "tools")
        or Path(entry["file"]).resolve().is_relative_to(ROOT / "src/tests")
    ]
    listings: dict[Path, probe.Listing] = {}
    with ThreadPoolExecutor(workers()) as pool:
        results = list(
            pool.map(lambda entry: clang(entry, fresh, touched, env, listings), fork)
        )
    checked = [lines for lines in results if lines is not None]
    return (
        sorted({line for lines in checked for line in lines}),
        len(checked),
        len(fork),
    )


# GCC's and Clang's names for warnings MSVC gives at the build's level: C4100,
# C4101 and C4189, C4018, and C4715. src/ has none of them, or the annotation
# check would fail every run, so one in a changed file is the change's own and
# the base need not be compiled.
MSVC_KINDS = (
    "-Wunused-parameter",
    "-Wunused-variable",
    "-Wsign-compare",
    "-Wreturn-type",
)
MSVC_WARNING = re.compile(
    rf"^(\S+?):(\d+):\d+: warning: .* \[({'|'.join(MSVC_KINDS)})\]$"
)
# A game source's compile as Ninja runs it. The Clang pass reads src/tests/.
GAME_COMPILE = re.compile(r" -o (\S+) -c (\S+/src/(?!tests/)\S+\.(?:c|cpp))$")


GAME_SOURCE = re.compile(r"^src/(?!tests/).*\.(c|cpp|h|hpp|inc)$")


def ninja(*tool: str) -> list[str]:
    """The lines of one of Ninja's read-only tools on the build."""
    program = migration.cmake_cache(BUILD)["CMAKE_MAKE_PROGRAM"]
    command = [program, "-C", str(BUILD), "-t", *tool]
    return subprocess.check_output(command, text=True).splitlines()


def readers(touched: set[Path]) -> tuple[list[tuple[Path, str]], set[Path]]:
    """The build's compiles, each with its source, that together read every touched
    file the build reads: each touched source's own, then for the headers those
    leave, as few others as cover them. Beside them the files none reads."""
    units = {
        match[1]: (Path(match[2]).resolve(), line)
        for line in ninja("commands")
        if (match := GAME_COMPILE.search(line))
        # Not a source deleted since the build was configured.
        and Path(match[2]).is_file()
    }
    reads: dict[str, set[Path]] = {
        unit: {source} & touched for unit, (source, _) in units.items()
    }
    names = {os.path.relpath(path, BUILD.resolve()): path for path in touched}
    names |= {str(path): path for path in touched}
    unit = ""
    for line in ninja("deps"):
        if not line.startswith(" "):
            unit = line.partition(":")[0]
        elif unit in reads and (path := names.get(line.strip())):
            reads[unit].add(path)
    chosen = [unit for unit, (source, _) in units.items() if source in touched]
    left = touched.difference(*(reads[unit] for unit in chosen))
    while (
        left
        and reads
        and (best := max(reads, key=lambda unit: len(reads[unit] & left)))
    ):
        if not reads[best] & left:
            break
        chosen.append(best)
        left -= reads[best]
    return [units[unit] for unit in chosen], left


def replayed(command: str, folder: Path, env: dict[str, str]) -> tuple[bool, list[str]]:
    """Whether one of the build's compiles passed, and its output lines. Under the
    build's own command and cache a compile it has run is read, not repeated."""
    argv = shlex.split(command)
    with tempfile.TemporaryDirectory(dir=folder) as scratch:
        for flag in ("-o", "-MF"):
            if flag in argv:
                argv[argv.index(flag) + 1] = f"{scratch}/{flag[1:]}"
        result = subprocess.run(
            argv, cwd=BUILD, env=env, capture_output=True, text=True, check=False
        )
    return not result.returncode, result.stderr.splitlines()


def warning_pass(paths: list[str]) -> bool:
    """Whether the build gave no warning of MSVC_KINDS in a changed file (#1553)."""
    touched = {
        (ROOT / path).resolve()
        for path in paths
        if GAME_SOURCE.match(path) and (ROOT / path).is_file()
    }
    if not touched:
        return True
    started = time.monotonic()
    statistics = OUT / "warnings-ccache.log"
    statistics.unlink(missing_ok=True)
    env = migration.compiler_cache_environment(migration.environment(), "candidate")
    env["CCACHE_STATSLOG"] = str(statistics)
    with (
        migration.candidate_lock(BUILD, shared=True),
        ThreadPoolExecutor(workers()) as pool,
    ):
        units, unread = readers(touched)
        results = list(pool.map(lambda unit: replayed(unit[1], OUT, env), units))
    if unread:
        names = sorted(str(path.relative_to(ROOT.resolve())) for path in unread)
        print(
            f"NOTE warnings not checked in {', '.join(names)}: no compile that "
            "build-rust has run reads them. Build first, unless they are another "
            "platform's"
        )
    found = set()
    for (source, _), (passed, lines) in zip(units, results, strict=True):
        if not passed:
            print(
                f"NOTE {source.relative_to(ROOT.resolve())} does not compile against "
                "build-rust, so its warnings are not checked; run python3 "
                "tools/migration.py build, then this again"
            )
        for match in filter(None, map(MSVC_WARNING.match, lines)):
            path = (BUILD / match[1]).resolve()
            if path in touched:
                found.add((path.relative_to(ROOT.resolve()), int(match[2]), match[0]))
    for path, line, text in sorted(found):
        reason = text.partition(" warning: ")[2]
        print(f"FAIL warning that MSVC gives too: {path}:{line}: {reason}")
    elapsed = time.monotonic() - started
    print(
        f"Warnings: {len(units)} compiles read for {len(touched)} changed files "
        f"in {elapsed:.0f}s{cache_use(statistics)}"
    )
    return not found


@contextmanager
def exclusive() -> Generator[None]:
    """One check at a time per worktree: each clears and fills the same tree.

    Each child inherits the lock's descriptor, so the lock outlasts a check
    stopped alone while its children still write to the tree."""
    OUT.mkdir(parents=True, exist_ok=True)
    with (OUT.parent / "compile-check.lock").open("w") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("waiting for another compile check in this worktree")
            fcntl.flock(handle, fcntl.LOCK_EX)
        HELD.append(handle.fileno())
        try:
            yield
        finally:
            HELD.remove(handle.fileno())


def check(base: str) -> int:
    with exclusive():
        return checked(base)


def _run_jobs(
    listed: list[tuple[str, list[str]]],
    linked: dict[str, str],
    env: dict[str, str],
) -> tuple[list[tuple[str, int, Path]], list[tuple[str, list[str]]]]:
    early_results, queued, direct_jobs = _collect_comparisons(listed, env)

    def execute_direct(job: tuple[str, list[str]]) -> tuple[str, int, Path]:
        name, command = job
        return run(name, command, linked if adapter_job(name) else env)

    # Every comparison has written its generated files by now.
    listings: dict[Path, probe.Listing] = {}

    def execute_queued(
        job: tuple[str, list[str], str | None, Path],
    ) -> tuple[str, int, Path]:
        name, argv, cwd, log = job
        argv, cache_env = probe.cached(argv, env, Path(cwd or ROOT), listings)
        return _run_queued_compile(name, argv, cwd, log, cache_env)

    with ThreadPoolExecutor(workers()) as pool:
        direct_futures = [pool.submit(execute_direct, job) for job in direct_jobs]
        queued_futures = [pool.submit(execute_queued, job) for job in queued]
        results = (
            early_results
            + [future.result() for future in direct_futures]
            + [future.result() for future in queued_futures]
        )
    return results, direct_jobs


def cache_use(log: Path) -> str:
    """The hits and misses ccache logged, with anything else it counted, such
    as a failed compile, which it never stores."""
    if not log.is_file():
        return ""
    counts = Counter(
        line for line in log.read_text().splitlines() if not line.startswith("#")
    )
    hits = counts.pop("direct_cache_hit", 0) + counts.pop("preprocessed_cache_hit", 0)
    misses = counts.pop("cache_miss", 0)
    others = "".join(
        f", {count} {name}"
        for name, count in sorted(counts.items())
        if not name.startswith(("direct_", "preprocessed_", "local_storage_"))
    )
    return f"; ccache: {hits} hits, {misses} misses{others}"


def _available_roles() -> tuple[str, ...]:
    if (migration.REFERENCE_BUILD / "compile_commands.json").is_file():
        return ROLES
    print(
        f"SKIP reference adapters: no built reference at {migration.REFERENCE_BUILD}; "
        "candidate adapters that read it, such as gui_network and multiplayer, fail. Run "
        "python3 tools/migration.py build to check them as CI does"
    )
    return ("candidate",)


def _planned_jobs(
    paths: list[str], abi: list[str]
) -> list[tuple[str, list[str]]] | None:
    """Jobs to run for `paths` and `abi`, or None when the check skips completely."""
    shared_harness = any(HARNESS_SHARED.match(path) for path in paths)
    sim_modules = {
        match[1] for path in paths if (match := SIM_MODULE.match(path)) is not None
    }
    probes = bool(abi) or any(COMPARISON_INPUTS.match(path) for path in paths)
    all_links = (
        probes or shared_harness or any(DEFINITIONS.match(path) for path in paths)
    )
    has_fork_tests = any(path.startswith("src/tests/") for path in paths)
    if not all_links and not sim_modules and not has_fork_tests:
        return None
    roles = _available_roles()
    link_reference: bool | set[str] = True if shared_harness else sim_modules
    if all_links:
        return jobs(probes, roles, link_reference, bool(abi))
    listed = (
        jobs(False, roles, link_reference, False, only=sim_modules)
        if sim_modules
        else []
    )
    return listed if (listed or has_fork_tests) else None


def _run_clang(
    paths: list[str], abi: list[str], fresh: Path, env: dict[str, str]
) -> list[str]:
    if not shutil.which("clang++", path=env.get("PATH")):
        print("Clang pass skipped: no clang++ on this host")
        return []
    started = time.monotonic()
    touched = {
        path.resolve() for path in [ROOT / p for p in paths] + [fresh / n for n in abi]
    }
    clang_statistics = OUT / "clang-ccache.log"
    clang_statistics.unlink(missing_ok=True)
    diagnostics, checked_count, listed_fork = clang_pass(
        touched, fresh, env | {"CCACHE_STATSLOG": str(clang_statistics)}
    )
    for line in diagnostics:
        print(f"FAIL clang: {line}")
    elapsed = time.monotonic() - started
    print(
        f"Clang pass: {checked_count} of {listed_fork} fork compiles read a touched file; "
        f"{elapsed:.0f}s{cache_use(clang_statistics)}"
    )
    return diagnostics


def checked(base: str) -> int:
    if not configured():
        print(
            "skipped: this worktree has no configured build-rust, and this check "
            "never configures one; CI compiles the probes and adapters. Warnings "
            "that MSVC gives too are NOT checked: only the merge queue would find one"
        )
        return 0
    OUT.mkdir(parents=True, exist_ok=True)
    fresh = OUT / "generated-abi"
    # Always regenerate: a selected run must compile against this tree's ABI.
    abi = generated_abi_changed(fresh)
    paths = changed(base)
    listed = _planned_jobs(paths, abi)
    if listed is None:
        print(
            "skipped: the change touches no shared header, generated ABI, probe, "
            "runtime adapter, game or Rust source, or fork test source"
        )
        return 0
    stale = str(BUILD / "generated-abi")
    # An adapter compiles and links against its build's own ABI, as CI's does.
    linked = migration.environment()
    env = dict(linked)
    linked["ADAPTER_BUILD_CHECK"] = "1"
    env["CPATH"] = env.get("CPATH", "").replace(stale, str(fresh))
    env["PROBE_COMPILE_ONLY"] = str(fresh)
    statistics = OUT / "ccache.log"
    statistics.unlink(missing_ok=True)
    env["CCACHE_STATSLOG"] = linked["CCACHE_STATSLOG"] = str(statistics)
    for folder in ("logs", "clang", "adapters", "probes", "queues"):
        shutil.rmtree(OUT / folder, ignore_errors=True)
        (OUT / folder).mkdir()
    started = time.monotonic()
    # A build older than the Rust declarations links against its old headers;
    # the fresh ones must still compile, as preflight checked before #1072.
    results, direct_jobs = _run_jobs(listed, linked, env)
    labels = {FAILED: "compile failed", RAN: "tried to run a program"}
    skipped = [result for result in results if result[1] == MISSING]
    for name, _code, log in skipped:
        print(
            f"SKIP {name}: needs an input only a full run generates, so its later "
            f"compiles were not checked; see {log}"
        )
    failed = [
        (name, code, log) for name, code, log in results if code not in (0, MISSING)
    ]
    for name, code, log in failed:
        print(f"FAIL {labels.get(code, 'error')}: {name}; see {log}")
    elapsed = time.monotonic() - started
    print(
        f"{len(results) - len(failed) - len(skipped)}/{len(results)} built in {elapsed:.0f}s"
        + (f", {len(skipped)} skipped" if skipped else "")
        + cache_use(statistics)
    )
    if any(adapter_job(name) for name, _command in direct_jobs) and (
        newer := newer_than_build(paths)
    ):
        print(
            f"NOTE build-rust predates {len(newer)} changed source(s), such as "
            f"{newer[0]}: the adapters linked against older objects, so a result "
            "here can be wrong; run python3 tools/migration.py build, then this again"
        )
    # A list, so that neither pass's failure hides the other's findings.
    broken = not all(
        [
            not include_removed(base, paths) or dedicated_pass(fresh, env),
            warning_pass(paths),
        ]
    )
    diagnostics = _run_clang(paths, abi, fresh, env)
    return 1 if failed or broken or diagnostics else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/rust-migration")
    parser.add_argument("--adapter", help=argparse.SUPPRESS)
    parser.add_argument("--comparison", help=argparse.SUPPRESS)
    parser.add_argument("--probes", help=argparse.SUPPRESS)
    parser.add_argument(
        "--role", choices=ROLES, default="candidate", help=argparse.SUPPRESS
    )
    parser.add_argument(
        "--stale",
        action="store_true",
        help="exit 1, saying why, when build-rust predates the latest base merge",
    )
    args = parser.parse_args()
    if args.stale:
        if reason := stale_build(args.base):
            print(reason)
        return int(bool(reason))
    if args.adapter or args.comparison or args.probes:
        return child(args.comparison, args.adapter, args.role, args.probes)
    return check(args.base)


if __name__ == "__main__":
    sys.exit(main())
